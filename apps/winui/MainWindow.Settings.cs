using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz;

public sealed partial class MainWindow
{
    private async void OnOpenPlaybackSettings(object sender, RoutedEventArgs args)
    {
        if (!Daemon.Connected)
        {
            ShowNotice("Connect to Kopuz to manage playback settings.");
            return;
        }
        try
        {
            var view = await Daemon.Api.GetConfigAsync(new GetConfigRequest(), cancellationToken: _lifetime.Token);
            if (view.Config is not { } config) return;
            var body = new StackPanel { Spacing = 14 };
            var edits = new List<Func<ConfigEdit?>>();
            void AddToggle(string title, SettingKey key, bool initial, Func<bool, ConfigEdit> edit)
            {
                var toggle = new ToggleSwitch { Header = title, IsOn = initial };
                var unlocked = AddSetting(body, view, key, toggle);
                if (unlocked) edits.Add(() => toggle.IsOn == initial ? null : edit(toggle.IsOn));
            }
            void AddChoice<T>(string title, SettingKey key, T initial, IEnumerable<SettingChoice<T>> options, Func<T, ConfigEdit> edit)
            {
                var choices = options.ToArray();
                var selected = choices.FirstOrDefault(choice => EqualityComparer<T>.Default.Equals(choice.Value, initial));
                var picker = new ComboBox
                {
                    Header = title, ItemsSource = choices, SelectedItem = selected ?? choices[0],
                    HorizontalAlignment = HorizontalAlignment.Stretch,
                };
                if (AddSetting(body, view, key, picker))
                    edits.Add(() => picker.SelectedItem is SettingChoice<T> choice && !ReferenceEquals(choice, selected ?? choices[0])
                        ? edit(choice.Value) : null);
            }

            var output = await ReadWindowsOutputDevicesAsync();
            var preferredDevice = config.HasOutputDevice ? config.OutputDevice : "";
            if (preferredDevice.Length > 0 && output.All(device => device.Value != preferredDevice))
                output.Add(new SettingChoice<string>("Configured output (unavailable)", preferredDevice));
            AddChoice("Audio output", SettingKey.OutputDevice, preferredDevice, output, value =>
            {
                var device = new OptionalString();
                if (value.Length > 0) device.Value = value;
                return new ConfigEdit { OutputDevice = device };
            });
            AddChoice("When the audio device changes", SettingKey.DeviceChangeBehavior, config.DeviceChangeBehavior,
                [new("Resume playback", DeviceChangeBehavior.Resume), new("Pause playback", DeviceChangeBehavior.Pause)],
                value => new ConfigEdit { DeviceChangeBehavior = value });
            AddChoice("Sample rate", SettingKey.SampleRateMode, config.SampleRateMode,
                [new("Use the device's sample rate", SampleRateMode.System), new("Match the source", SampleRateMode.Source)],
                value => new ConfigEdit { SampleRateMode = value });
            AddChoice("Audio channels", SettingKey.ChannelMode, config.ChannelMode,
                [new("Stereo", ChannelMode.Stereo), new("Mono", ChannelMode.Mono), new("Left only", ChannelMode.LeftOnly),
                 new("Right only", ChannelMode.RightOnly), new("Swap left and right", ChannelMode.SwapLeftRight)],
                value => new ConfigEdit { ChannelMode = value });

            var gain = config.ReplayGain ?? new ReplayGainSettings();
            AddChoice("ReplayGain", SettingKey.ReplayGain, gain.Mode,
                [new("Off", ReplayGainMode.Off), new("Match tracks", ReplayGainMode.Track),
                 new("Match albums", ReplayGainMode.Album), new("Automatic", ReplayGainMode.Auto)], value =>
                {
                    var updated = gain.Clone();
                    updated.Mode = value;
                    return new ConfigEdit { ReplayGain = updated };
                });

            var crossfade = new NumberBox
            {
                Header = "Crossfade (seconds)", Minimum = 0, Maximum = 12, SmallChange = 1,
                Value = config.CrossfadeSeconds, SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline,
            };
            if (AddSetting(body, view, SettingKey.CrossfadeSeconds, crossfade))
            {
                edits.Add(() => double.IsFinite(crossfade.Value) && crossfade.Value != config.CrossfadeSeconds
                    ? new ConfigEdit { CrossfadeSeconds = (uint)Math.Round(crossfade.Value) } : null);
            }
            AddToggle("Smart crossfade", SettingKey.SmartCrossfade, !config.HasSmartCrossfade || config.SmartCrossfade,
                value => new ConfigEdit { SmartCrossfade = value });
            AddToggle("Exclusive audio output", SettingKey.ExclusiveOutput, config.ExclusiveOutput,
                value => new ConfigEdit { ExclusiveOutput = value });
            AddToggle("Play radio when the queue ends", SettingKey.AutoplayRadio, config.AutoplayRadio,
                value => new ConfigEdit { AutoplayRadio = value });
            AddToggle("Skip explicit tracks", SettingKey.SkipExplicit, config.SkipExplicit,
                value => new ConfigEdit { SkipExplicit = value });
            AddToggle("Prefer local lyrics", SettingKey.PreferLocalLyrics, config.PreferLocalLyrics,
                value => new ConfigEdit { PreferLocalLyrics = value });
            AddToggle("Cache streamed tracks for offline listening", SettingKey.OfflineCacheEnabled,
                !config.HasOfflineCacheEnabled || config.OfflineCacheEnabled, value => new ConfigEdit { OfflineCacheEnabled = value });

            string[] refused = [];
            var saved = await EditDialogAsync("Playback settings", body, async token =>
            {
                var request = new EditConfigRequest();
                request.Edits.AddRange(edits.Select(create => create()).OfType<ConfigEdit>());
                if (request.Edits.Count == 0) return null;
                var report = await Daemon.Api.EditConfigAsync(request, cancellationToken: token);
                refused = report.Outcomes.Where(outcome => outcome.OutcomeCase != EditOutcome.OutcomeOneofCase.Applied)
                    .Select(outcome => outcome.Invalid?.Reason ?? "A managed setting could not be changed.").ToArray();
                return null;
            }, "Save");
            if (saved && refused.Length > 0) ShowNotice(string.Join("\n", refused), InfoBarSeverity.Error);
        }
        catch (RpcException error)
        {
            ShowError(error);
        }
    }

    private async Task<List<SettingChoice<string>>> ReadWindowsOutputDevicesAsync()
    {
        var devices = new List<SettingChoice<string>> { new("Windows default", "") };
        try
        {
            var result = await Daemon.Api.GetOutputDevicesAsync(new GetOutputDevicesRequest(), cancellationToken: _lifetime.Token);
            devices.AddRange(result.Devices.Where(device => device.Id.Length > 0)
                .DistinctBy(device => device.Id).Select(device => new SettingChoice<string>(device.Name, device.Id)));
        }
        catch (RpcException error) when (error.StatusCode == StatusCode.Unimplemented)
        {
        }
        return devices;
    }

    private sealed record SettingChoice<T>(string Label, T Value)
    {
        public override string ToString() => Label;
    }

    private static bool AddSetting(StackPanel body, ConfigView view, SettingKey key, Control control)
    {
        body.Children.Add(control);
        var locked = view.Locks.FirstOrDefault(item => item.Key == key);
        if (locked is null) return true;
        control.IsEnabled = false;
        var source = locked.ByCase switch
        {
            SettingLock.ByOneofCase.ManagedFile => locked.ManagedFile,
            SettingLock.ByOneofCase.DropIn => locked.DropIn,
            SettingLock.ByOneofCase.EnvVar => locked.EnvVar,
            _ => "",
        };
        body.Children.Add(new TextBlock { Text = $"Managed by {source}", Opacity = .7, TextWrapping = TextWrapping.Wrap });
        return false;
    }
}
