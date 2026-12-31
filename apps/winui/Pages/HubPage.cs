using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz.Pages;

/// <summary>Kopuz Hub: account sign-in, sync, end-to-end encryption key, devices, remote control, and Jam sessions.</summary>
public sealed partial class HubPage : KopuzPage
{
    private readonly StackPanel _body = new() { Spacing = 12, Padding = new Thickness(36, 16, 36, 40) };
    private readonly List<(ToggleSwitch Toggle, Func<Config, bool> Read)> _switches = [];
    private bool _syncingSwitches;
    private bool _subscribed;
    private CancellationTokenSource? _sso;

    public HubPage()
    {
        Loaded += (_, _) =>
        {
            if (_subscribed) return;
            _subscribed = true;
            Session.ConfigChanged += SyncSwitches;
            Session.HubChanged += Reload;
        };
        Unloaded += (_, _) =>
        {
            if (!_subscribed) return;
            _subscribed = false;
            Session.ConfigChanged -= SyncSwitches;
            Session.HubChanged -= Reload;
        };
        var title = new TextBlock { Text = WireText.T("Kopuz Hub"), Style = (Style)Application.Current.Resources["PageTitle"], Margin = new Thickness(36, 28, 36, 0) };
        var root = new Grid();
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition());
        var scroller = Column(_body);
        Grid.SetRow(scroller, 1);
        root.Children.Add(title);
        root.Children.Add(scroller);
        Content = root;
    }

    public override string? Section => "Hub";

    protected override void ShowDisconnected()
    {
        _body.Children.Clear();
        _body.Children.Add(Disconnected());
    }

    protected override void ShowError(RpcException error)
    {
        _body.Children.Clear();
        _body.Children.Add(Message("\uE783", "Couldn't load Kopuz Hub", Session.DescribeError(error), ("Try again", Reload, true)));
    }

    protected override async Task LoadAsync(CancellationToken token)
    {
        _body.Children.Clear();
        _switches.Clear();
        _body.Children.Add(LoadingView("Loading Kopuz Hub…"));

        var status = await Session.Daemon.Api.GetHubStatusAsync(new GetHubStatusRequest(), cancellationToken: token);
        var jam = await Session.Daemon.Api.GetJamStatusAsync(new GetJamStatusRequest(), cancellationToken: token);
        HubSyncStatus? sync = null;
        HubAccountKeyStatus? keyStatus = null;
        HubDeviceList? devices = null;
        if (status.SignedIn)
        {
            try { sync = await Session.Daemon.Api.GetHubSyncStatusAsync(new GetHubSyncStatusRequest(), cancellationToken: token); } catch (RpcException) { }
            try { keyStatus = await Session.Daemon.Api.GetHubAccountKeyStatusAsync(new GetHubAccountKeyStatusRequest(), cancellationToken: token); } catch (RpcException) { }
            try { devices = await Session.Daemon.Api.HubListDevicesAsync(new HubListDevicesRequest(), cancellationToken: token); } catch (RpcException) { }
        }
        token.ThrowIfCancellationRequested();

        _body.Children.Clear();
        Extras.SetJamActive(jam.Active is not null);
        var isPublicHub = string.IsNullOrEmpty(status.HubUrl) || status.HubUrl.Contains("kopuz.moe", StringComparison.OrdinalIgnoreCase);
        AddServerSection(status);
        AddAccountSection(status, token);
        AddJamSection(jam, status.SignedIn, isPublicHub);
        if (status.SignedIn)
        {
            AddSyncAndKeySection(sync, keyStatus);
            AddHubSettingsSection();
            AddDevicesSection(devices);
        }
    }

    private void SectionHeader(string text)
    {
        var h = new TextBlock
        {
            Text = WireText.T(text),
            Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
            Margin = new Thickness(0, 12, 0, 4),
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetHeadingLevel(h, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
        _body.Children.Add(h);
    }

    private Border Card(UIElement child) => new()
    {
        Style = (Style)Application.Current.Resources["Card"],
        Child = child,
    };

    private static SettingLock? LockFor(SettingKey key) =>
        Session.ConfigView?.Locks.FirstOrDefault(l => l.Key == key);

    private void AddServerSection(HubStatus status)
    {
        SectionHeader("Server");
        var locked = LockFor(SettingKey.HubUrl);
        var box = new TextBox
        {
            Text = Session.Config?.HasHubUrl == true ? Session.Config.HubUrl : status.HubUrl,
            PlaceholderText = "https://hub.kopuz.moe",
            IsEnabled = locked is null,
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(box, WireText.T("Hub server address"));
        var save = new Button { Content = WireText.T("Save"), IsEnabled = locked is null };
        save.Click += async (_, _) =>
        {
            save.IsEnabled = false;
            if (await SettingsPage.ApplyAsync(new ConfigEdit { HubUrl = box.Text.Trim() }))
            {
                await Session.RefreshConfigAsync();
                Reload();
            }
            save.IsEnabled = locked is null;
        };
        var row = new Grid { ColumnSpacing = 8 };
        row.ColumnDefinitions.Add(new ColumnDefinition());
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.Children.Add(box);
        Grid.SetColumn(save, 1);
        row.Children.Add(save);
        var stack = new StackPanel { Spacing = 6, Children = { row } };
        if (locked is not null)
            stack.Children.Add(new TextBlock
            {
                Text = Session.DescribeLock(locked),
                Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                Foreground = global::Kopuz.Theme.Brush("AccentTextFillColorPrimaryBrush"),
            });
        _body.Children.Add(Card(stack));
    }

    private void AddAccountSection(HubStatus status, CancellationToken token)
    {
        SectionHeader("Account");
        if (!status.SignedIn)
        {
            var signIn = new Button { Content = WireText.T("Sign in"), Style = (Style)Application.Current.Resources["AccentButtonStyle"], HorizontalAlignment = HorizontalAlignment.Stretch };
            signIn.Click += (_, _) => _ = SignInDialogAsync(register: false);
            var register = new Button { Content = WireText.T("Create account"), HorizontalAlignment = HorizontalAlignment.Stretch };
            register.Click += (_, _) => _ = SignInDialogAsync(register: true);
            var buttons = new StackPanel { Spacing = 8, HorizontalAlignment = HorizontalAlignment.Left, MinWidth = 240, Children = { signIn, register } };
            var sso = new Button { Visibility = Visibility.Collapsed, HorizontalAlignment = HorizontalAlignment.Stretch };
            sso.Click += async (_, _) =>
            {
                // A retry replaces the attempt still waiting on a closed browser tab.
                _sso?.Cancel();
                var attempt = _sso = CancellationTokenSource.CreateLinkedTokenSource(Session.Lifetime);
                if (await Session.Try(_ => Session.Daemon.Api.HubSsoLoginAsync(new HubSsoLoginRequest(), cancellationToken: attempt.Token).ResponseAsync))
                    Reload();
            };
            buttons.Children.Add(UiText.Skip(sso));
            _ = ShowSsoAsync(sso, token);
            var stack = new StackPanel
            {
                Spacing = 8,
                Children =
                {
                    new TextBlock { Text = WireText.T("Sign in to Kopuz Hub"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] },
                    new TextBlock { Text = $"Sync your library, control playback remotely, and host Jam sessions ({status.HubUrl}).", TextWrapping = TextWrapping.Wrap, Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") },
                    buttons,
                },
            };
            _body.Children.Add(Card(stack));
            return;
        }

        var user = status.User;
        var signOut = new Button { Content = WireText.T("Sign out") };
        signOut.Click += async (_, _) =>
        {
            if (!await Dialogs.ConfirmDestructiveAsync("Sign out of Kopuz Hub?", "Sync and Jam will stop on this device until you sign in again.", "Sign out")) return;
            if (await Session.Try(t => Session.Daemon.Api.HubLogoutAsync(new HubLogoutRequest { UserId = status.User?.UserId ?? "" }, cancellationToken: t).ResponseAsync))
                Reload();
        };
        var row = new Grid { ColumnSpacing = 12 };
        row.ColumnDefinitions.Add(new ColumnDefinition());
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var info = new StackPanel { Spacing = 2 };
        info.Children.Add(UiText.Skip(new TextBlock { Text = user?.DisplayName is { Length: > 0 } name ? name : user?.Email ?? WireText.T("Signed in"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] }));
        info.Children.Add(UiText.Skip(new TextBlock { Text = Format.Join(user?.Email, status.HubUrl), Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") }));
        Grid.SetColumn(signOut, 1);
        row.Children.Add(info);
        row.Children.Add(signOut);
        _body.Children.Add(Card(row));
    }

    // Loaded after the page: an unreachable hub must not hold up the sign-in card.
    private static async Task ShowSsoAsync(Button button, CancellationToken token)
    {
        try
        {
            var provider = await Session.Daemon.Api.GetHubSsoProviderAsync(new GetHubSsoProviderRequest(), cancellationToken: token);
            if (provider.DisplayName.Length == 0) return;
            button.Content = WireText.F("Continue with { $provider }", provider.DisplayName);
            button.Visibility = Visibility.Visible;
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException or ObjectDisposedException) { }
    }

    private async Task SignInDialogAsync(bool register)
    {
        _sso?.Cancel();
        var email = new TextBox { Header = WireText.T("Email"), PlaceholderText = "you@example.com" };
        var password = new PasswordBox { Header = WireText.T("Password") };
        var displayName = new TextBox { Header = WireText.T("Display name"), PlaceholderText = WireText.T("Optional") };
        var body = new StackPanel { Spacing = 12, MinWidth = 360, Children = { email, password } };
        if (register) body.Children.Add(displayName);
        var ok = await Dialogs.EditAsync(register ? "Create Kopuz Hub account" : "Sign in to Kopuz Hub", body, async cancel =>
        {
            if (string.IsNullOrWhiteSpace(email.Text) || password.Password.Length == 0)
                return "Enter your email and password.";
            if (register)
            {
                await Session.Daemon.Api.HubRegisterAsync(new HubRegisterRequest
                {
                    Email = email.Text.Trim(),
                    Password = password.Password,
                    DisplayName = displayName.Text.Trim(),
                }, cancellationToken: cancel);
            }
            else
            {
                await Session.Daemon.Api.HubLoginAsync(new HubLoginRequest
                {
                    Email = email.Text.Trim(),
                    Password = password.Password,
                }, cancellationToken: cancel);
            }
            return null;
        }, register ? "Create account" : "Sign in");
        if (ok) Reload();
    }

    private void AddJamSection(JamStatus jam, bool signedIn, bool isPublicHub)
    {
        SectionHeader("Jam");
        if (jam.HasLastError && jam.LastError.Length > 0)
        {
            _body.Children.Add(new InfoBar
            {
                IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Warning,
                Title = WireText.T("Jam connection issue"), Message = jam.LastError,
            });
        }
        if (jam.Active is { } room)
        {
            var stack = new StackPanel { Spacing = 10 };
            var head = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
            head.Children.Add(UiText.Skip(new TextBlock { Text = room.Name, Style = (Style)Application.Current.Resources["SubtitleTextBlockStyle"] }));
            if (!jam.Connected)
                head.Children.Add(new TextBlock
                {
                    Text = WireText.T("Reconnecting…"),
                    VerticalAlignment = VerticalAlignment.Center,
                    Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                    Foreground = global::Kopuz.Theme.Brush("SystemFillColorCautionBrush"),
                });
            stack.Children.Add(head);
            stack.Children.Add(UiText.Skip(new TextBlock
            {
                Text = Format.Join($"Invite code: {room.InviteCode}", Format.Count(room.Members.Count, "member"), WireText.T(room.IsHost ? "Host" : "Guest")),
                Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
            }));

            var canControl = room.IsHost || room.Policy == JamControlPolicy.Everyone;
            var canQueue = room.IsHost || room.Policy is JamControlPolicy.Everyone or JamControlPolicy.HostTransportSharedQueue;

            var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
            var copyCode = new Button { Content = WireText.T("Copy invite") };
            copyCode.Click += (_, _) =>
            {
                if (Actions.TryCopyText(room.InviteUrl.Length > 0 ? room.InviteUrl : room.InviteCode))
                    Session.Notify("Copied Jam invite", InfoBarSeverity.Success);
            };
            actions.Children.Add(copyCode);

            if (canQueue && Session.Daemon.Track is { } playing)
            {
                var addCurrent = new Button { Content = WireText.T("Add playing song") };
                addCurrent.Click += async (_, _) =>
                {
                    if (await Session.Try(t => Session.Daemon.Api.JamEnqueueAsync(
                        new JamEnqueueRequest { TrackKeys = { playing.Key } }, cancellationToken: t).ResponseAsync))
                        Reload();
                };
                actions.Children.Add(addCurrent);
            }

            if (canControl && room.Playback is { Queue.Count: > 0 } playback)
            {
                var toggleJam = new Button { Content = WireText.T(playback.Playing ? "Pause Jam" : "Play Jam") };
                toggleJam.Click += async (_, _) =>
                {
                    var positionMs = CurrentJamPositionMs(room, playback);
                    if (await Session.Try(t => Session.Daemon.Api.JamSetPlaybackAsync(
                        new JamSetPlaybackRequest { CurrentIndex = playback.CurrentIndex, Playing = !playback.Playing, PositionMs = positionMs },
                        cancellationToken: t).ResponseAsync))
                        Reload();
                };
                actions.Children.Add(toggleJam);
            }

            var leave = new Button { Content = WireText.T("Leave Jam") };
            leave.Click += async (_, _) =>
            {
                if (!await Dialogs.ConfirmDestructiveAsync("Leave Jam?", room.IsHost ? "Leaving ends this Jam session." : "You'll stop listening with this room.", "Leave"))
                    return;
                if (await Session.Try(t => Session.Daemon.Api.JamLeaveAsync(new JamLeaveRequest(), cancellationToken: t).ResponseAsync))
                {
                    await Extras.RefreshJamAsync();
                    Reload();
                }
            };
            actions.Children.Add(leave);
            stack.Children.Add(actions);

            if (room.Members.Count > 0)
            {
                var names = string.Join(", ", room.Members.Select(m => m.IsHost ? $"{m.DisplayName} ({WireText.T("host")})" : m.DisplayName));
                stack.Children.Add(UiText.Skip(new TextBlock { Text = $"{WireText.T("Listening")}: {names}", TextWrapping = TextWrapping.Wrap, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"] }));
            }

            if (room.Playback is { Queue.Count: > 0 } jamPlayback)
            {
                stack.Children.Add(new TextBlock
                {
                    Text = $"{WireText.T("Shared queue")} ({jamPlayback.Queue.Count})",
                    Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
                    Margin = new Thickness(0, 6, 0, 0),
                });
                for (var i = 0; i < jamPlayback.Queue.Count; i++)
                {
                    var idx = (uint)i;
                    var entry = jamPlayback.Queue[i];
                    var isCurrent = idx == jamPlayback.CurrentIndex;
                    var qRow = new Grid { ColumnSpacing = 8 };
                    qRow.ColumnDefinitions.Add(new ColumnDefinition());
                    qRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                    var info = new StackPanel { Spacing = 1 };
                    info.Children.Add(UiText.Skip(new TextBlock
                    {
                        Text = entry.Title,
                        Foreground = isCurrent ? global::Kopuz.Theme.Brush("AccentTextFillColorPrimaryBrush") : global::Kopuz.Theme.Brush("TextFillColorPrimaryBrush"),
                        TextTrimming = TextTrimming.CharacterEllipsis,
                    }));
                    info.Children.Add(UiText.Skip(new TextBlock
                    {
                        Text = Format.Join(entry.Artist, entry.AddedByName.Length > 0 ? $"Added by {entry.AddedByName}" : null),
                        Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                        Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
                        TextTrimming = TextTrimming.CharacterEllipsis,
                    }));
                    qRow.Children.Add(info);
                    var rowActions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4, VerticalAlignment = VerticalAlignment.Center };
                    if (canControl)
                    {
                        var jumpBtn = new Button { Style = (Style)Application.Current.Resources["SubtleButton"], Padding = new Thickness(6), Content = new FontIcon { Glyph = "\uF5B0", FontSize = 12 } };
                        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(jumpBtn, $"Play {entry.Title}");
                        jumpBtn.Click += async (_, _) =>
                        {
                            if (await Session.Try(t => Session.Daemon.Api.JamSetPlaybackAsync(
                                new JamSetPlaybackRequest { CurrentIndex = idx, Playing = true, PositionMs = 0 }, cancellationToken: t).ResponseAsync))
                                Reload();
                        };
                        rowActions.Children.Add(jumpBtn);
                    }
                    if (canQueue && !isCurrent)
                    {
                        var removeBtn = new Button { Style = (Style)Application.Current.Resources["SubtleButton"], Padding = new Thickness(6), Content = new FontIcon { Glyph = "\uE711", FontSize = 12 } };
                        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(removeBtn, $"Remove {entry.Title}");
                        var entryId = entry.EntryId;
                        removeBtn.Click += async (_, _) =>
                        {
                            if (await Session.Try(t => Session.Daemon.Api.JamRemoveTrackAsync(
                                new JamRemoveTrackRequest { EntryId = entryId }, cancellationToken: t).ResponseAsync))
                                Reload();
                        };
                        rowActions.Children.Add(removeBtn);
                    }
                    Grid.SetColumn(rowActions, 1);
                    qRow.Children.Add(rowActions);
                    stack.Children.Add(qRow);
                }
            }
            _body.Children.Add(Card(stack));
            return;
        }

        var create = new Button { Content = WireText.T("Start Jam"), Style = (Style)Application.Current.Resources["AccentButtonStyle"], IsEnabled = signedIn };
        create.Click += (_, _) => _ = CreateJamAsync();
        var join = new Button { Content = WireText.T("Join with code"), IsEnabled = signedIn };
        join.Click += (_, _) => _ = JoinJamAsync();
        var content = new StackPanel
        {
            Spacing = 8,
            Children =
            {
                new TextBlock
                {
                    Text = WireText.T(signedIn ? "Listen together in real time with a shared queue." : "Sign in to Kopuz Hub to host or join Jam sessions."),
                    TextWrapping = TextWrapping.Wrap,
                    Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
                },
                new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { create, join } },
            },
        };
        _body.Children.Add(Card(content));
    }

    private async Task CreateJamAsync()
    {
        var name = new TextBox { Header = WireText.T("Room name"), PlaceholderText = WireText.T("Listening party") };
        var policy = new ComboBox { Header = WireText.T("Who can control playback"), MinWidth = 240 };
        policy.Items.Add(new ComboBoxItem { Content = WireText.T("Host transport, shared queue"), Tag = JamControlPolicy.HostTransportSharedQueue });
        policy.Items.Add(new ComboBoxItem { Content = WireText.T("Everyone"), Tag = JamControlPolicy.Everyone });
        policy.Items.Add(new ComboBoxItem { Content = WireText.T("Host only"), Tag = JamControlPolicy.HostOnly });
        policy.SelectedIndex = 0;
        var seed = new CheckBox { Content = WireText.T("Seed with current queue"), IsChecked = true };
        var body = new StackPanel { Spacing = 12, MinWidth = 360, Children = { name, policy, seed } };
        var ok = await Dialogs.EditAsync("Start Jam", body, async cancel =>
        {
            var chosen = (policy.SelectedItem as ComboBoxItem)?.Tag is JamControlPolicy p ? p : JamControlPolicy.HostTransportSharedQueue;
            await Session.Daemon.Api.JamCreateAsync(new JamCreateRequest
            {
                Name = string.IsNullOrWhiteSpace(name.Text) ? "Jam" : name.Text.Trim(),
                Policy = chosen,
                SeedCurrentQueue = seed.IsChecked == true,
            }, cancellationToken: cancel);
            return null;
        }, "Start");
        if (ok)
        {
            await Extras.RefreshJamAsync();
            Reload();
        }
    }

    private async Task JoinJamAsync()
    {
        var code = new TextBox { Header = WireText.T("Invite code"), PlaceholderText = WireText.T("Paste invite code") };
        var body = new StackPanel { Spacing = 12, MinWidth = 340, Children = { code } };
        var ok = await Dialogs.EditAsync("Join Jam", body, async cancel =>
        {
            if (string.IsNullOrWhiteSpace(code.Text)) return "Enter an invite code.";
            await Session.Daemon.Api.JamJoinAsync(new JamJoinRequest { InviteCode = code.Text.Trim() }, cancellationToken: cancel);
            return null;
        }, "Join");
        if (ok)
        {
            await Extras.RefreshJamAsync();
            Reload();
        }
    }

    private void AddSyncAndKeySection(HubSyncStatus? sync, HubAccountKeyStatus? key)
    {
        SectionHeader("Sync & Encryption");
        if (sync is { HasLastError: true, LastError.Length: > 0 })
        {
            _body.Children.Add(new InfoBar
            {
                IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Error,
                Title = WireText.T("Sync error"), Message = sync.LastError,
            });
        }
        var syncBtn = new Button { Content = WireText.T("Sync now"), IsEnabled = sync?.Syncing != true };
        syncBtn.Click += async (_, _) =>
        {
            syncBtn.IsEnabled = false;
            if (await Session.Try(t => Session.Daemon.Api.HubSyncNowAsync(new HubSyncNowRequest(), cancellationToken: t).ResponseAsync))
                Reload();
            syncBtn.IsEnabled = true;
        };
        var lastSynced = sync is { LastSyncedAtUnix: > 0 }
            ? $"{WireText.T("Last synced")}: {DateTimeOffset.FromUnixTimeSeconds(sync.LastSyncedAtUnix).ToLocalTime():g}"
            : null;
        var syncText = sync is null
            ? WireText.T("Sync status unavailable.")
            : Format.Join(
                WireText.T(sync.Enabled ? "Enabled" : "Disabled"),
                WireText.T(sync.Syncing ? "Syncing…" : sync.Connected ? "Connected" : "Offline"),
                sync.PendingOps > 0 ? $"{sync.PendingOps} pending" : WireText.T("Up to date"),
                lastSynced);
        var syncRow = new Grid { ColumnSpacing = 12 };
        syncRow.ColumnDefinitions.Add(new ColumnDefinition());
        syncRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        syncRow.Children.Add(UiText.Skip(new TextBlock { Text = syncText, VerticalAlignment = VerticalAlignment.Center, TextWrapping = TextWrapping.Wrap }));
        Grid.SetColumn(syncBtn, 1);
        syncRow.Children.Add(syncBtn);
        _body.Children.Add(Card(syncRow));

        var keyStack = new StackPanel { Spacing = 8 };
        keyStack.Children.Add(UiText.Skip(new TextBlock
        {
            Text = key is null ? WireText.T("Account key status unavailable.") : key.Present ? $"{WireText.T("Account key ready")} ({key.Fingerprint})" : WireText.T("No encryption key on this device yet."),
            TextWrapping = TextWrapping.Wrap,
            Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
        }));
        var keyBtns = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        if (key is null)
        {
            var retry = new Button { Content = WireText.T("Retry") };
            retry.Click += (_, _) => Reload();
            keyBtns.Children.Add(retry);
        }
        else if (!key.Present)
        {
            var create = new Button { Content = WireText.T("Create key") };
            create.Click += async (_, _) =>
            {
                create.IsEnabled = false;
                if (await Session.Try(t => Session.Daemon.Api.CreateHubAccountKeyAsync(new CreateHubAccountKeyRequest(), cancellationToken: t).ResponseAsync))
                    Reload();
                else
                    create.IsEnabled = true;
            };
            keyBtns.Children.Add(create);
        }
        else
        {
            var export = new Button { Content = WireText.T("Copy recovery code") };
            export.Click += async (_, _) =>
            {
                try
                {
                    var code = await Session.Daemon.Api.ExportHubAccountKeyAsync(new ExportHubAccountKeyRequest(), cancellationToken: Session.Lifetime);
                    if (Actions.TryCopyText(code.RecoveryCode))
                        Session.Notify("Copied recovery code to clipboard", InfoBarSeverity.Success);
                }
                catch (RpcException error)
                {
                    Session.Error(error);
                }
            };
            keyBtns.Children.Add(export);
        }
        var import = new Button { Content = WireText.T(key?.Present == true ? "Replace recovery code" : "Import recovery code") };
        import.Click += async (_, _) =>
        {
            var replace = key is null || key.Present;
            if (replace && !await Dialogs.ConfirmDestructiveAsync(
                    key?.Present == true ? "Replace this device's encryption key?" : "Set this device's encryption key?",
                    "If this code belongs to a different key, this device can no longer read what was encrypted with the old one. Keep the old recovery code before replacing.",
                    "Continue")) return;
            var input = new TextBox { Header = WireText.T("Recovery code"), PlaceholderText = WireText.T("Paste recovery code") };
            var ok = await Dialogs.EditAsync(replace ? "Replace account key" : "Import account key", new StackPanel { Spacing = 12, MinWidth = 360, Children = { input } }, async cancel =>
            {
                if (string.IsNullOrWhiteSpace(input.Text)) return "Enter your recovery code.";
                await Session.Daemon.Api.ImportHubAccountKeyAsync(new ImportHubAccountKeyRequest { RecoveryCode = input.Text.Trim(), Replace = replace }, cancellationToken: cancel);
                return null;
            }, replace ? "Replace" : "Import");
            if (ok) Reload();
        };
        keyBtns.Children.Add(import);
        keyStack.Children.Add(keyBtns);
        _body.Children.Add(Card(keyStack));
    }

    private void AddHubSettingsSection()
    {
        var config = Session.Config;
        if (config is null) return;
        SectionHeader("Remote control & sync options");
        var stack = new StackPanel { Spacing = 12 };
        stack.Children.Add(ConfigToggle("Sync playlists and settings", SettingKey.HubSyncEnabled, c => c.HasHubSyncEnabled && c.HubSyncEnabled, v => new ConfigEdit { HubSyncEnabled = v }));
        stack.Children.Add(ConfigToggle("Allow remote control", SettingKey.HubRemoteControlEnabled, c => c.HasHubRemoteControlEnabled && c.HubRemoteControlEnabled, v => new ConfigEdit { HubRemoteControlEnabled = v }));
        stack.Children.Add(ConfigToggle("Allow public remote control", SettingKey.HubPublicRemoteControlEnabled, c => c.HasHubPublicRemoteControlEnabled && c.HubPublicRemoteControlEnabled, v => new ConfigEdit { HubPublicRemoteControlEnabled = v }));
        _body.Children.Add(Card(stack));
    }

    private void SyncSwitches()
    {
        if (_syncingSwitches || Session.Config is not { } config) return;
        _syncingSwitches = true;
        try
        {
            foreach (var (toggle, read) in _switches) toggle.IsOn = read(config);
        }
        finally
        {
            _syncingSwitches = false;
        }
    }

    private Grid ConfigToggle(string label, SettingKey key, Func<Config, bool> read, Func<bool, ConfigEdit> edit)
    {
        var locked = LockFor(key);
        var row = new Grid { ColumnSpacing = 12 };
        row.ColumnDefinitions.Add(new ColumnDefinition());
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Spacing = 2 };
        text.Children.Add(new TextBlock { Text = WireText.T(label) });
        if (locked is not null)
            text.Children.Add(new TextBlock
            {
                Text = Session.DescribeLock(locked),
                Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                Foreground = global::Kopuz.Theme.Brush("AccentTextFillColorPrimaryBrush"),
            });
        row.Children.Add(text);
        var toggle = new ToggleSwitch
        {
            IsOn = Session.Config is { } config && read(config),
            OnContent = WireText.T("On"),
            OffContent = WireText.T("Off"),
            MinWidth = 0,
            IsEnabled = locked is null,
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(toggle, WireText.T(label));
        _switches.Add((toggle, read));
        toggle.Toggled += async (_, _) =>
        {
            if (_syncingSwitches) return;
            var wanted = toggle.IsOn;
            toggle.IsEnabled = false;
            try
            {
                if (await SettingsPage.ApplyAsync(edit(wanted))) await Session.RefreshConfigAsync();
            }
            finally
            {
                _syncingSwitches = true;
                toggle.IsOn = Session.Config is { } current ? read(current) : !wanted;
                _syncingSwitches = false;
                toggle.IsEnabled = locked is null;
            }
        };
        Grid.SetColumn(toggle, 1);
        row.Children.Add(toggle);
        return row;
    }

    private void AddDevicesSection(HubDeviceList? devices)
    {
        if (devices is null || devices.Devices.Count == 0) return;
        SectionHeader("Devices");
        foreach (var dev in devices.Devices)
        {
            var row = new Grid { ColumnSpacing = 12 };
            row.ColumnDefinitions.Add(new ColumnDefinition());
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            var info = new StackPanel { Spacing = 2 };
            info.Children.Add(UiText.Skip(new TextBlock { Text = dev.IsCurrent ? $"{dev.Name} ({WireText.T("this device")})" : dev.Name, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] }));
            info.Children.Add(UiText.Skip(new TextBlock { Text = dev.Platform, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") }));
            row.Children.Add(info);
            if (!dev.IsCurrent)
            {
                var revoke = new Button { Content = WireText.T("Revoke") };
                var devId = dev.DeviceId;
                var devName = dev.Name;
                revoke.Click += async (_, _) =>
                {
                    if (!await Dialogs.ConfirmDestructiveAsync("Revoke device?", $"Sign out \"{devName}\" from Kopuz Hub?", "Revoke")) return;
                    if (await Session.Try(t => Session.Daemon.Api.HubRevokeDeviceAsync(new HubRevokeDeviceRequest { DeviceId = devId }, cancellationToken: t).ResponseAsync))
                        Reload();
                };
                Grid.SetColumn(revoke, 1);
                row.Children.Add(revoke);
            }
            _body.Children.Add(Card(row));
        }
    }

    private static ulong CurrentJamPositionMs(JamRoomState room, JamPlaybackInfo playback)
    {
        if (!playback.Playing) return playback.AnchorPositionMs;
        var localNowMs = DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();
        var serverNow = localNowMs + room.ClockOffsetMs;
        var elapsed = Math.Max(0L, serverNow - playback.AnchorServerMs);
        var raw = playback.AnchorPositionMs + (ulong)elapsed;
        var index = (int)playback.CurrentIndex;
        if (index >= 0 && index < playback.Queue.Count && playback.Queue[index].DurationMs is > 0 and var duration)
            return Math.Min(raw, duration);
        return raw;
    }
}
