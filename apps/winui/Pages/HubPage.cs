using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.ApplicationModel.DataTransfer;

namespace Kopuz.Pages;

/// <summary>Kopuz Hub: account sign-in, sync, end-to-end encryption key, devices, remote control, and Jam sessions.</summary>
public sealed partial class HubPage : KopuzPage
{
    private readonly StackPanel _body = new() { Spacing = 12, Padding = new Thickness(36, 16, 36, 40) };
    private readonly List<(ToggleSwitch Toggle, Func<Config, bool> Read)> _switches = [];
    private bool _syncingSwitches;

    public HubPage()
    {
        Loaded += (_, _) => Session.ConfigChanged += SyncSwitches;
        Unloaded += (_, _) => Session.ConfigChanged -= SyncSwitches;
        var title = new TextBlock { Text = "Kopuz Hub", Style = (Style)Application.Current.Resources["PageTitle"], Margin = new Thickness(36, 28, 36, 0) };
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
        AddAccountSection(status);
        AddJamSection(jam, status.SignedIn);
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
            Text = text,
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

    private void AddAccountSection(HubStatus status)
    {
        SectionHeader("Account");
        if (!status.SignedIn)
        {
            var signIn = new Button { Content = "Sign in", Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
            signIn.Click += (_, _) => _ = SignInDialogAsync(register: false);
            var register = new Button { Content = "Create account" };
            register.Click += (_, _) => _ = SignInDialogAsync(register: true);
            var buttons = new StackPanel { Spacing = 8, HorizontalAlignment = HorizontalAlignment.Left, Children = { signIn, register } };
            var authButtons = new List<Button> { signIn, register };
            foreach (var (provider, label) in new[] { (HubOauthProvider.Google, "Google"), (HubOauthProvider.Apple, "Apple"), (HubOauthProvider.Facebook, "Facebook") })
            {
                var oauth = new Button { Content = WireText.F("Continue with { $provider }", label), HorizontalAlignment = HorizontalAlignment.Stretch };
                oauth.Click += async (_, _) =>
                {
                    if (authButtons.Any(button => !button.IsEnabled)) return;
                    foreach (var button in authButtons) button.IsEnabled = false;
                    try
                    {
                        if (await Extras.HubOAuthAsync(provider, label)) Reload();
                    }
                    finally
                    {
                        foreach (var button in authButtons) button.IsEnabled = true;
                    }
                };
                buttons.Children.Add(oauth);
                authButtons.Add(oauth);
            }
            signIn.HorizontalAlignment = HorizontalAlignment.Stretch;
            register.HorizontalAlignment = HorizontalAlignment.Stretch;
            var stack = new StackPanel
            {
                Spacing = 8,
                Children =
                {
                    new TextBlock { Text = "Sign in to Kopuz Hub", Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] },
                    new TextBlock { Text = $"Sync your library, control playback remotely, and host Jam sessions ({status.HubUrl}).", TextWrapping = TextWrapping.Wrap, Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") },
                    buttons,
                },
            };
            _body.Children.Add(Card(stack));
            return;
        }

        var user = status.User;
        var signOut = new Button { Content = "Sign out" };
        signOut.Click += async (_, _) =>
        {
            if (!await Dialogs.ConfirmAsync("Sign out of Kopuz Hub?", "Sync and Jam will stop on this device until you sign in again.", "Sign out")) return;
            if (await Session.Try(t => Session.Daemon.Api.HubLogoutAsync(new HubLogoutRequest { UserId = status.User?.UserId ?? "" }, cancellationToken: t).ResponseAsync))
                Reload();
        };
        var row = new Grid { ColumnSpacing = 12 };
        row.ColumnDefinitions.Add(new ColumnDefinition());
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var info = new StackPanel { Spacing = 2 };
        info.Children.Add(new TextBlock { Text = user?.DisplayName is { Length: > 0 } name ? name : user?.Email ?? "Signed in", Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] });
        info.Children.Add(new TextBlock { Text = Format.Join(user?.Email, status.HubUrl), Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") });
        Grid.SetColumn(signOut, 1);
        row.Children.Add(info);
        row.Children.Add(signOut);
        _body.Children.Add(Card(row));
    }

    private async Task SignInDialogAsync(bool register)
    {
        var email = new TextBox { Header = "Email", PlaceholderText = "you@example.com" };
        var password = new PasswordBox { Header = "Password" };
        var displayName = new TextBox { Header = "Display name", PlaceholderText = "Optional" };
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

    private void AddJamSection(JamStatus jam, bool signedIn)
    {
        SectionHeader("Jam");
        if (jam.Active is { } room)
        {
            var stack = new StackPanel { Spacing = 8 };
            stack.Children.Add(new TextBlock { Text = room.Name, Style = (Style)Application.Current.Resources["SubtitleTextBlockStyle"] });
            stack.Children.Add(new TextBlock
            {
                Text = Format.Join($"Invite code: {room.InviteCode}", Format.Count(room.Members.Count, "member"), room.IsHost ? "Host" : "Guest"),
                Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
            });
            var copyCode = new Button { Content = "Copy invite" };
            copyCode.Click += (_, _) =>
            {
                var pkg = new DataPackage();
                pkg.SetText(room.InviteUrl.Length > 0 ? room.InviteUrl : room.InviteCode);
                Clipboard.SetContent(pkg);
                Session.Notify("Copied Jam invite");
            };
            var leave = new Button { Content = "Leave Jam" };
            leave.Click += async (_, _) =>
            {
                if (await Session.Try(t => Session.Daemon.Api.JamLeaveAsync(new JamLeaveRequest(), cancellationToken: t).ResponseAsync))
                {
                    await Extras.RefreshJamAsync();
                    Reload();
                }
            };
            stack.Children.Add(new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { copyCode, leave } });
            if (room.Members.Count > 0)
            {
                var names = string.Join(", ", room.Members.Select(m => m.IsHost ? $"{m.DisplayName} (host)" : m.DisplayName));
                stack.Children.Add(new TextBlock { Text = $"Listening: {names}", TextWrapping = TextWrapping.Wrap, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"] });
            }
            _body.Children.Add(Card(stack));
            return;
        }

        var create = new Button { Content = "Start Jam", Style = (Style)Application.Current.Resources["AccentButtonStyle"], IsEnabled = signedIn };
        create.Click += (_, _) => _ = CreateJamAsync();
        var join = new Button { Content = "Join with code", IsEnabled = signedIn };
        join.Click += (_, _) => _ = JoinJamAsync();
        var content = new StackPanel
        {
            Spacing = 8,
            Children =
            {
                new TextBlock { Text = "Listen together in real time with a shared queue.", TextWrapping = TextWrapping.Wrap, Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") },
                new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { create, join } },
            },
        };
        _body.Children.Add(Card(content));
    }

    private async Task CreateJamAsync()
    {
        var name = new TextBox { Header = "Room name", PlaceholderText = "Listening party" };
        var policy = new ComboBox { Header = "Who can control playback", MinWidth = 240 };
        policy.Items.Add(new ComboBoxItem { Content = "Host transport, shared queue", Tag = JamControlPolicy.HostTransportSharedQueue });
        policy.Items.Add(new ComboBoxItem { Content = "Everyone", Tag = JamControlPolicy.Everyone });
        policy.Items.Add(new ComboBoxItem { Content = "Host only", Tag = JamControlPolicy.HostOnly });
        policy.SelectedIndex = 0;
        var seed = new CheckBox { Content = "Seed with current queue", IsChecked = true };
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
        var code = new TextBox { Header = "Invite code", PlaceholderText = "Paste invite code" };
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
        var syncBtn = new Button { Content = "Sync now" };
        syncBtn.Click += async (_, _) =>
        {
            syncBtn.IsEnabled = false;
            if (await Session.Try(t => Session.Daemon.Api.HubSyncNowAsync(new HubSyncNowRequest(), cancellationToken: t).ResponseAsync))
                Reload();
            syncBtn.IsEnabled = true;
        };
        var syncText = sync is null
            ? "Sync status unavailable."
            : Format.Join(sync.Enabled ? "Enabled" : "Disabled", sync.Connected ? "Connected" : "Offline", sync.PendingOps > 0 ? $"{sync.PendingOps} pending" : "Up to date");
        var syncRow = new Grid { ColumnSpacing = 12 };
        syncRow.ColumnDefinitions.Add(new ColumnDefinition());
        syncRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        syncRow.Children.Add(new TextBlock { Text = syncText, VerticalAlignment = VerticalAlignment.Center, TextWrapping = TextWrapping.Wrap });
        Grid.SetColumn(syncBtn, 1);
        syncRow.Children.Add(syncBtn);
        _body.Children.Add(Card(syncRow));

        var keyStack = new StackPanel { Spacing = 8 };
        keyStack.Children.Add(new TextBlock
        {
            Text = key is null ? "Account key status unavailable." : key.Present ? $"Account key ready ({key.Fingerprint})" : "No encryption key on this device yet.",
            TextWrapping = TextWrapping.Wrap,
            Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush"),
        });
        var keyBtns = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        if (key is null)
        {
            // Unknown is not absent: offering creation here would hit an existing key.
            var retry = new Button { Content = "Retry" };
            retry.Click += (_, _) => Reload();
            keyBtns.Children.Add(retry);
        }
        else if (!key.Present)
        {
            var create = new Button { Content = "Create key" };
            create.Click += async (_, _) =>
            {
                // A second request in flight would replace the first key.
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
            var export = new Button { Content = "Copy recovery code" };
            export.Click += async (_, _) =>
            {
                try
                {
                    var code = await Session.Daemon.Api.ExportHubAccountKeyAsync(new ExportHubAccountKeyRequest(), cancellationToken: Session.Lifetime);
                    var pkg = new DataPackage();
                    pkg.SetText(code.RecoveryCode);
                    Clipboard.SetContent(pkg);
                    Session.Notify("Copied recovery code to clipboard");
                }
                catch (RpcException error)
                {
                    Session.Error(error);
                }
            };
            keyBtns.Children.Add(export);
        }
        var import = new Button { Content = key?.Present == true ? "Replace recovery code" : "Import recovery code" };
        import.Click += async (_, _) =>
        {
            var replace = key is null || key.Present;
            if (replace && !await Dialogs.ConfirmAsync(
                    key?.Present == true ? "Replace this device's encryption key?" : "Set this device's encryption key?",
                    "If this code belongs to a different key, this device can no longer read what was encrypted with the old one. Keep the old recovery code before replacing.",
                    "Continue")) return;
            var input = new TextBox { Header = "Recovery code", PlaceholderText = "Paste recovery code" };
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
        stack.Children.Add(ConfigToggle("Sync playlists and settings", c => c.HasHubSyncEnabled && c.HubSyncEnabled, v => new ConfigEdit { HubSyncEnabled = v }));
        stack.Children.Add(ConfigToggle("Allow remote control", c => c.HasHubRemoteControlEnabled && c.HubRemoteControlEnabled, v => new ConfigEdit { HubRemoteControlEnabled = v }));
        stack.Children.Add(ConfigToggle("Allow public remote control", c => c.HasHubPublicRemoteControlEnabled && c.HubPublicRemoteControlEnabled, v => new ConfigEdit { HubPublicRemoteControlEnabled = v }));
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

    private Grid ConfigToggle(string label, Func<Config, bool> read, Func<bool, ConfigEdit> edit)
    {
        var row = new Grid { ColumnSpacing = 12 };
        row.ColumnDefinitions.Add(new ColumnDefinition());
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.Children.Add(new TextBlock { Text = label, VerticalAlignment = VerticalAlignment.Center });
        var toggle = new ToggleSwitch { IsOn = Session.Config is { } config && read(config), OnContent = "On", OffContent = "Off" };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(toggle, label);
        _switches.Add((toggle, read));
        toggle.Toggled += async (_, _) =>
        {
            if (_syncingSwitches) return;
            var wanted = toggle.IsOn;
            toggle.IsEnabled = false;
            try
            {
                if (await Session.Edit(edit(wanted))) await Session.RefreshConfigAsync();
            }
            finally
            {
                _syncingSwitches = true;
                toggle.IsOn = Session.Config is { } current ? read(current) : !wanted;
                _syncingSwitches = false;
                toggle.IsEnabled = true;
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
            info.Children.Add(new TextBlock { Text = dev.IsCurrent ? $"{dev.Name} (this device)" : dev.Name, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] });
            info.Children.Add(new TextBlock { Text = dev.Platform, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = global::Kopuz.Theme.Brush("TextFillColorSecondaryBrush") });
            row.Children.Add(info);
            if (!dev.IsCurrent)
            {
                var revoke = new Button { Content = "Revoke" };
                var devId = dev.DeviceId;
                var devName = dev.Name;
                revoke.Click += async (_, _) =>
                {
                    if (!await Dialogs.ConfirmAsync("Revoke device?", $"Sign out \"{devName}\" from Kopuz Hub?", "Revoke")) return;
                    if (await Session.Try(t => Session.Daemon.Api.HubRevokeDeviceAsync(new HubRevokeDeviceRequest { DeviceId = devId }, cancellationToken: t).ResponseAsync))
                        Reload();
                };
                Grid.SetColumn(revoke, 1);
                row.Children.Add(revoke);
            }
            _body.Children.Add(Card(row));
        }
    }
}
