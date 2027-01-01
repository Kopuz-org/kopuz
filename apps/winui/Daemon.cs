using System.ComponentModel;
using System.Diagnostics;
using System.IO.Pipes;
using System.Runtime.CompilerServices;
using System.Security.Principal;
using Grpc.Core;
using Grpc.Net.Client;
using Kopuz.V1;
using Microsoft.UI.Dispatching;

namespace Kopuz;

public enum DaemonConnectionPhase
{
    Connecting,
    StartingDaemon,
    Connected,
    DaemonMissing,
    PipeOwnershipError,
    ProtoMismatch,
    Disconnected,
}

/// <summary>
/// The one connection to kopuzd: dials its named pipe, starts it when nothing answers, and follows
/// the event stream off the UI thread. Views bind to its properties and send every command through it.
/// </summary>
public sealed class Daemon : INotifyPropertyChanged, IDisposable
{
    private const int StartTries = 3;
    private const uint WireRevision = 4;

    private readonly DispatcherQueue _ui;
    private readonly CancellationTokenSource _stop = new();
    private readonly CancellationToken _lifetime;
    private readonly GrpcChannel _channel;
    private readonly V1.Kopuz.KopuzClient _client;
    private CancellationTokenSource? _retryDelay;
    private volatile Process? _spawnedProcess;
    private volatile bool _launchedOwnDaemon;

    private bool _connected;
    private DaemonConnectionPhase _phase = DaemonConnectionPhase.Connecting;
    private string _status = "Starting the Kopuz service…";
    private bool _playing;
    private string _title = "Nothing playing";
    private string _artist = "";
    private bool _loaded;
    private string _commandError = "";
    private double _positionMs;
    private long _positionTime;
    private long _stateReceivedAt;
    private ulong _bufferedMs;
    private ulong? _stateRev;
    internal ulong? PositionToken { get; private set; }
    private bool _positionPlaying;

    internal V1.Kopuz.KopuzClient Api => _client;
    internal PlayerState? State { get; private set; }
    internal event Action? CatalogChanged;
    internal event Action<Table>? TableInvalidated;
    internal event Action<SourceStatusEvent>? SourceStatusChanged;
    internal event Action? QueueChanged;
    internal event Action? StateChanged;
    internal event Action? JobsChanged;
    internal event Action? Resynced;
    internal event Action? BufferedChanged;
    internal event Action<NetworkStatus>? NetworkChanged;
    internal event Action<Notice>? Noticed;
    internal event Action? ConfigChanged;
    internal event Action? TrackChanged;
    internal event Action<JobProgress>? JobProgressed;
    internal event Action<JobFinished>? JobEnded;
    internal event Action<UpdateStatus>? UpdateChanged;

    public Daemon(DispatcherQueue ui)
    {
        _ui = ui;
        _lifetime = _stop.Token;
        var handler = new SocketsHttpHandler
        {
            ConnectCallback = async (_, token) =>
            {
                var pipe = new NamedPipeClientStream(".", PipeName, PipeDirection.InOut, PipeOptions.Asynchronous);
                try
                {
                    await pipe.ConnectAsync(2000, token).ConfigureAwait(false);
                    try
                    {
                        var owner = pipe.GetAccessControl().GetOwner(typeof(SecurityIdentifier));
                        if (!Equals(owner, User))
                            throw new UnauthorizedAccessException($"{PipeName} is not owned by this user");
                    }
                    catch (UnauthorizedAccessException)
                    {
                        throw;
                    }
                    catch (Exception aclError)
                    {
                        throw new UnauthorizedAccessException($"Cannot verify ownership of {PipeName}: {aclError.Message}", aclError);
                    }
                    return pipe;
                }
                catch
                {
                    await pipe.DisposeAsync().ConfigureAwait(false);
                    throw;
                }
            },
        };
        _channel = GrpcChannel.ForAddress("http://localhost", new GrpcChannelOptions
        {
            HttpHandler = handler,
            DisposeHttpClient = true,
            MaxReceiveMessageSize = 64 * 1024 * 1024,
            MaxSendMessageSize = 32 * 1024 * 1024,
        });
        _client = new V1.Kopuz.KopuzClient(_channel);
    }

    public event PropertyChangedEventHandler? PropertyChanged;

    private static SecurityIdentifier? User { get; } = WindowsIdentity.GetCurrent().User;

    public static string PipeName { get; } = Environment.GetEnvironmentVariable("KOPUZ_SOCKET") is { Length: > 0 } socket
        ? NormalizePipeName(socket)
        : $"{App.Channel}-{User?.Value}";

    internal bool LaunchedOwn
    {
        get
        {
            if (!_launchedOwnDaemon) return false;
            var process = _spawnedProcess;
            if (process is null) return false;
            try
            {
                if (process.HasExited)
                {
                    _launchedOwnDaemon = false;
                    return false;
                }
                return true;
            }
            catch (InvalidOperationException)
            {
                _launchedOwnDaemon = false;
                return false;
            }
        }
    }

    private static string NormalizePipeName(string socket)
    {
        const string prefix = @"\\.\pipe\";
        if (socket.StartsWith(prefix, StringComparison.OrdinalIgnoreCase))
            return socket[prefix.Length..];
        return socket.Replace('\\', '-').Replace('/', '-').Replace(':', '-').TrimStart('-');
    }

    public bool Connected
    {
        get => _connected;
        private set
        {
            if (Set(ref _connected, value))
                Changed(nameof(CanTransport));
        }
    }

    public DaemonConnectionPhase Phase { get => _phase; private set => Set(ref _phase, value); }
    public string Status { get => _status; private set => Set(ref _status, value); }

    public bool Playing
    {
        get => _playing;
        private set
        {
            if (Set(ref _playing, value))
            {
                Changed(nameof(ToggleGlyph));
                Changed(nameof(ToggleLabel));
            }
        }
    }

    public bool Loaded
    {
        get => _loaded;
        private set
        {
            if (Set(ref _loaded, value))
                Changed(nameof(CanTransport));
        }
    }

    public bool CanTransport => Connected && Loaded;
    public string CommandError { get => _commandError; private set => Set(ref _commandError, value); }
    public string Title { get => _title; private set => Set(ref _title, value); }
    public string Artist { get => _artist; private set => Set(ref _artist, value); }
    internal TrackInfo? Track { get; private set; }
    internal ulong BufferedMs => _bufferedMs;

    public string ToggleGlyph => Playing ? "\uE769" : "\uE768";
    public string ToggleLabel => Playing ? "Pause" : "Play";

    public void Start() => _ = Task.Run(() => FollowAsync(_lifetime));

    /// <summary>Wakes the reconnect loop immediately when the user clicks Retry.</summary>
    public void RetryNow()
    {
        try { _retryDelay?.Cancel(); }
        catch (ObjectDisposedException) { }
    }

    public void Toggle() => Send(token => _client.ToggleAsync(new ToggleRequest(), cancellationToken: token).ResponseAsync);
    public void Next() => Send(token => _client.NextAsync(new NextRequest(), cancellationToken: token).ResponseAsync);
    public void Previous() => Send(token => _client.PreviousAsync(new PreviousRequest(), cancellationToken: token).ResponseAsync);
    public void Pause() => Send(token => _client.PauseAsync(new PauseRequest(), cancellationToken: token).ResponseAsync);

    internal void PauseOnQuit()
    {
        if (!LaunchedOwn || !Connected) return;
        try
        {
            Task.Run(() => _client.PauseAsync(
                new PauseRequest(),
                deadline: DateTime.UtcNow.AddSeconds(2)).ResponseAsync)
                .Wait(TimeSpan.FromSeconds(2));
        }
        catch (Exception error) when (error is AggregateException or RpcException or OperationCanceledException or ObjectDisposedException)
        {
        }
    }

    internal void SetSpeed(float speed)
    {
        Send(token => _client.SetSpeedAsync(new V1.SetSpeed { Speed = speed }, cancellationToken: token).ResponseAsync);
        // Keep local interpolation in sync immediately if State exists.
        if (State is not null && speed > 0)
        {
            _positionMs = PositionMs;
            _positionTime = Stopwatch.GetTimestamp();
            State.Speed = speed;
        }
    }

    internal float Speed => State is { Speed: > 0 } state ? state.Speed : 1;

    internal ulong DaemonNowMs => State is null
        ? 0
        : State.NowMs + (ulong)Math.Max(0, Stopwatch.GetElapsedTime(_stateReceivedAt).TotalMilliseconds);

    internal void SetSleepTimer(V1.SetSleepTimer request) => Send(token =>
        _client.SetSleepTimerAsync(request, cancellationToken: token).ResponseAsync);

    internal void Seek(ulong milliseconds) => Send(token =>
        _client.SeekAsync(new Seek { PositionMs = milliseconds }, cancellationToken: token).ResponseAsync);

    internal async Task<bool> TrySeekAsync(ulong milliseconds, ulong? playbackToken = null, bool reportError = false)
    {
        var token = _lifetime;
        try
        {
            var request = new Seek { PositionMs = milliseconds };
            if (playbackToken is { } expected) request.ExpectedToken = expected;
            await _client.SeekAsync(request, cancellationToken: token).ResponseAsync;
            if (reportError) SetCommandError("");
            return true;
        }
        catch (RpcException error) when (!token.IsCancellationRequested)
        {
            if (reportError && error.StatusCode is not (StatusCode.FailedPrecondition or StatusCode.Aborted))
                SetCommandError(Session.DescribeError(error));
            return false;
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException or ObjectDisposedException)
        {
            return false;
        }
    }

    internal void SetVolume(float volume) => Send(token =>
        _client.SetVolumeAsync(new SetVolume { Volume = volume }, cancellationToken: token).ResponseAsync);

    internal void SetMuted(bool muted) => Send(token =>
        _client.SetMutedAsync(new SetMuted { Muted = muted }, cancellationToken: token).ResponseAsync);

    internal void SetMode(SetMode mode) => Send(token =>
        _client.SetModeAsync(mode, cancellationToken: token).ResponseAsync);

    internal void Play(QueueContext context, uint? index = null, bool? shuffle = null) =>
        ChangeQueue(context, QueueMode.Replace, index, shuffle);

    internal int QueueGeneration { get; private set; }
    internal int ReserveQueueGeneration() => ++QueueGeneration;

    internal void ChangeQueue(QueueContext context, QueueMode mode, uint? index = null, bool? shuffle = null)
    {
        var request = new SetQueueRequest { Mode = mode, Context = context };
        if (index.HasValue) request.StartIndex = index.Value;
        if (shuffle.HasValue) request.Shuffle = shuffle.Value;
        if (mode == QueueMode.Replace) QueueGeneration++;
        Send(token => _client.SetQueueAsync(request, cancellationToken: token).ResponseAsync);
    }

    internal async Task<(bool Ok, StatusCode? Status, int Generation)> TryChangeQueueAsync(QueueContext context, QueueMode mode, bool? shuffle = null)
    {
        var generation = mode == QueueMode.Replace ? ++QueueGeneration : QueueGeneration;
        var token = _lifetime;
        try
        {
            var req = new SetQueueRequest { Mode = mode, Context = context };
            if (shuffle.HasValue) req.Shuffle = shuffle.Value;
            await _client.SetQueueAsync(req, cancellationToken: token).ResponseAsync;
            SetCommandError("");
            return (true, null, generation);
        }
        catch (RpcException error) when (!token.IsCancellationRequested)
        {
            SetCommandError(Session.DescribeError(error));
            return (false, error.StatusCode, generation);
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException or ObjectDisposedException)
        {
            return (false, StatusCode.Cancelled, generation);
        }
    }

    internal void EditQueue(QueueEditRequest edit) => Send(token =>
        _client.EditQueueAsync(edit, cancellationToken: token).ResponseAsync);

    internal async Task<bool> TryEditQueueAsync(QueueEditRequest edit)
    {
        var token = _lifetime;
        try
        {
            await _client.EditQueueAsync(edit, cancellationToken: token).ResponseAsync;
            SetCommandError("");
            return true;
        }
        catch (RpcException error) when (!token.IsCancellationRequested)
        {
            SetCommandError(Session.DescribeError(error));
            return false;
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException or ObjectDisposedException)
        {
            return false;
        }
    }

    internal async Task<bool> TrySetFavoriteAsync(string key, bool favorite)
    {
        var token = _lifetime;
        try
        {
            await _client.SetFavoriteAsync(new FavoriteRequest { Key = key, Favorite = favorite },
                cancellationToken: token).ResponseAsync;
            SetCommandError("");
            return true;
        }
        catch (RpcException error) when (!token.IsCancellationRequested)
        {
            SetCommandError(Session.DescribeError(error));
            return false;
        }
        catch (Exception error) when (error is RpcException or OperationCanceledException or ObjectDisposedException)
        {
            return false;
        }
    }

    internal ulong PositionMs
    {
        get
        {
            var speed = State is { Speed: > 0 } state ? state.Speed : 1;
            var elapsed = _positionPlaying ? Stopwatch.GetElapsedTime(_positionTime).TotalMilliseconds * speed : 0;
            var raw = Math.Max(0, _positionMs + elapsed);
            var duration = State?.Row is { HasDurationMs: true, Kind: not TrackKind.Radio } row && row.DurationMs > 0 ? row.DurationMs : 0UL;
            return duration > 0 ? Math.Min(duration, (ulong)raw) : (ulong)raw;
        }
    }

    public void Dispose()
    {
        try { _retryDelay?.Cancel(); }
        catch (ObjectDisposedException) { }
        _stop.Cancel();
        _channel.Dispose();
        _launchedOwnDaemon = false;
        _spawnedProcess?.Dispose();
        _spawnedProcess = null;
    }

    private void SetCommandError(string message) => Dispatch(() =>
    {
        if (message.Length > 0 && _commandError == message)
            _commandError = "";
        CommandError = message;
    });

    private void Dispatch(Action update)
    {
        if (_lifetime.IsCancellationRequested) return;
        _ui.TryEnqueue(() =>
        {
            if (!_lifetime.IsCancellationRequested) update();
            else WindowLog.Write("discarded queued daemon update during shutdown");
        });
    }

    private async Task WaitRetryAsync(TimeSpan delay, CancellationToken token)
    {
        using var wake = CancellationTokenSource.CreateLinkedTokenSource(token);
        _retryDelay = wake;
        try
        {
            await Task.Delay(delay, wake.Token).ConfigureAwait(false);
        }
        catch (OperationCanceledException) when (!token.IsCancellationRequested)
        {
            // Manual RetryNow() woke the wait early.
        }
        finally
        {
            if (ReferenceEquals(_retryDelay, wake)) _retryDelay = null;
        }
    }

    private async Task FollowAsync(CancellationToken token)
    {
        var starts = 0;
        var backoffSeconds = 2;
        while (!token.IsCancellationRequested)
        {
            try
            {
                if (_spawnedProcess is { HasExited: true })
                    _launchedOwnDaemon = false;
                var status = await _client.GetStatusAsync(
                    new GetStatusRequest(),
                    deadline: DateTime.UtcNow.AddSeconds(5),
                    cancellationToken: token).ResponseAsync.ConfigureAwait(false);
                if (status.ProtoRevision != WireRevision)
                {
                    Report(false, DaemonConnectionPhase.ProtoMismatch,
                        $"kopuzd protocol revision {status.ProtoRevision} does not match this app ({WireRevision}).");
                    await WaitRetryAsync(TimeSpan.FromSeconds(5), token).ConfigureAwait(false);
                    continue;
                }
                Dispatch(() => _stateRev = null);
                var initialState = await _client.GetPlayerStateAsync(
                    new GetPlayerStateRequest(),
                    deadline: DateTime.UtcNow.AddSeconds(5),
                    cancellationToken: token).ResponseAsync.ConfigureAwait(false);
                var receivedAt = Stopwatch.GetTimestamp();
                // Mark Connected before Show() so artwork requests triggered by TrackChanged succeed.
                Report(true, DaemonConnectionPhase.Connected, "");
                Show(initialState, receivedAt);
                NotifyCatalogAndQueue();
                starts = 0;
                backoffSeconds = 2;
                var firstResync = true;
                using var call = _client.Subscribe(new SubscribeRequest(), cancellationToken: token);
                await foreach (var envelope in call.ResponseStream.ReadAllAsync(token).ConfigureAwait(false))
                {
                    if (firstResync && envelope.Event?.KindCase == Event.KindOneofCase.Resync)
                    {
                        firstResync = false;
                        // Refresh player state after Subscribe attaches so changes between initial GetPlayerState and Subscribe aren't lost.
                        var synced = await _client.GetPlayerStateAsync(
                            new GetPlayerStateRequest(),
                            deadline: DateTime.UtcNow.AddSeconds(5),
                            cancellationToken: token).ResponseAsync.ConfigureAwait(false);
                        Show(synced, Stopwatch.GetTimestamp());
                        continue;
                    }
                    firstResync = false;
                    await HandleAsync(envelope.Event, token).ConfigureAwait(false);
                }
                Report(false, DaemonConnectionPhase.Disconnected, "The Kopuz service closed the connection.");
            }
            catch (Exception error) when (token.IsCancellationRequested &&
                error is OperationCanceledException or RpcException or ObjectDisposedException)
            {
                return;
            }
            catch (RpcException error)
            {
                if (error.Status.DebugException?.GetBaseException() is UnauthorizedAccessException)
                {
                    Report(false, DaemonConnectionPhase.PipeOwnershipError,
                        $"Pipe {PipeName} is owned by another user or elevated process. Close it and retry.");
                    await WaitRetryAsync(TimeSpan.FromSeconds(5), token).ConfigureAwait(false);
                    continue;
                }
                var daemonAlreadyAlive = _spawnedProcess is { HasExited: false };
                if (!daemonAlreadyAlive && starts < StartTries && (error.StatusCode == StatusCode.Unavailable ||
                    error.Status.DebugException?.GetBaseException() is TimeoutException))
                {
                    starts++;
                    var launchError = StartDaemon();
                    if (launchError is not null)
                    {
                        Report(false, DaemonConnectionPhase.DaemonMissing, launchError);
                        starts = StartTries;
                    }
                    else
                    {
                        Report(false, DaemonConnectionPhase.StartingDaemon, "Starting the Kopuz service…");
                    }
                }
                else if (daemonAlreadyAlive)
                {
                    Report(false, DaemonConnectionPhase.StartingDaemon, "Waiting for the Kopuz service to finish starting…");
                }
                else
                {
                    var detail = !string.IsNullOrWhiteSpace(error.Status.Detail) ? error.Status.Detail : "Waiting for kopuzd…";
                    Report(false, starts >= StartTries ? DaemonConnectionPhase.DaemonMissing : DaemonConnectionPhase.Disconnected, detail);
                }
            }
            catch (Exception error)
            {
                WindowLog.Write($"follow error {error.GetType().Name}: {error.Message}");
                Report(false, DaemonConnectionPhase.Disconnected, error.Message);
            }
            try
            {
                await WaitRetryAsync(TimeSpan.FromSeconds(backoffSeconds), token).ConfigureAwait(false);
                backoffSeconds = Math.Min(10, backoffSeconds + 1);
            }
            catch (OperationCanceledException)
            {
                return;
            }
        }
    }

    private async Task HandleAsync(Event? update, CancellationToken token)
    {
        var receivedAt = Stopwatch.GetTimestamp();
        switch (update?.KindCase)
        {
            case Event.KindOneofCase.PlayerState:
                Show(update.PlayerState, receivedAt);
                break;
            case Event.KindOneofCase.Resync:
                var state = await _client.GetPlayerStateAsync(
                    new GetPlayerStateRequest(),
                    deadline: DateTime.UtcNow.AddSeconds(5),
                    cancellationToken: token).ResponseAsync.ConfigureAwait(false);
                Show(state, Stopwatch.GetTimestamp());
                NotifyCatalogAndQueue();
                Dispatch(() => Resynced?.Invoke());
                break;
            case Event.KindOneofCase.Position:
                var position = update.Position;
                Dispatch(() =>
                {
                    if (PositionToken == position.Token)
                        SetPosition(position.PositionMs, position.Playing, receivedAt);
                });
                break;
            case Event.KindOneofCase.Buffered:
                var buffered = update.Buffered;
                Dispatch(() =>
                {
                    if (PositionToken == buffered.Token)
                    {
                        _bufferedMs = ComputeBufferedMs(buffered.Ranges, Track is { HasDurationMs: true } ? Track.DurationMs : 0);
                        BufferedChanged?.Invoke();
                    }
                });
                break;
            case Event.KindOneofCase.LibraryInvalidated:
                var table = update.LibraryInvalidated.Table;
                Dispatch(() => TableInvalidated?.Invoke(table));
                break;
            case Event.KindOneofCase.SourceStatus:
                var sourceStatus = update.SourceStatus;
                Dispatch(() => SourceStatusChanged?.Invoke(sourceStatus));
                break;
            case Event.KindOneofCase.QueueChanged:
                Dispatch(() => QueueChanged?.Invoke());
                break;
            case Event.KindOneofCase.JobProgress:
                var progress = update.JobProgress;
                Dispatch(() =>
                {
                    JobProgressed?.Invoke(progress);
                    JobsChanged?.Invoke();
                });
                break;
            case Event.KindOneofCase.JobFinished:
                var finished = update.JobFinished;
                Dispatch(() =>
                {
                    JobEnded?.Invoke(finished);
                    JobsChanged?.Invoke();
                });
                break;
            case Event.KindOneofCase.Update:
                var status = update.Update;
                Dispatch(() => UpdateChanged?.Invoke(status));
                break;
            case Event.KindOneofCase.Notice:
                var notice = update.Notice;
                Dispatch(() => Noticed?.Invoke(notice));
                break;
            case Event.KindOneofCase.ConfigChanged:
                Dispatch(() => ConfigChanged?.Invoke());
                break;
            case Event.KindOneofCase.NetworkStatus:
                var network = update.NetworkStatus;
                Dispatch(() => NetworkChanged?.Invoke(network));
                break;
            case Event.KindOneofCase.FrontendPrefsChanged:
                break;
        }
    }

    private void Show(PlayerState state, long receivedAt)
    {
        var playing = state.Phase == Kopuz.V1.Phase.Playing || state.Intent?.Loading is not null;
        var row = state.Fading?.Row ?? state.Row;
        Dispatch(() =>
        {
            if (_stateRev is { } seen && state.Rev < seen) return;
            _stateRev = state.Rev;
            State = state;
            _stateReceivedAt = receivedAt;
            PositionToken = state.Fading?.FromToken ?? state.Intent?.Committed?.Token ?? state.Intent?.Loading?.Token;
            var anchor = state.Position;
            var speed = state.Speed > 0 ? state.Speed : 1;
            var age = anchor is { Playing: true } && state.NowMs >= anchor.AtMs ? (state.NowMs - anchor.AtMs) * (double)speed : 0;
            SetPosition((anchor?.Ms ?? 0) + age, anchor?.Playing == true, receivedAt);
            _bufferedMs = ComputeBufferedMs(state.Buffered, row is { HasDurationMs: true } ? row.DurationMs : 0);
            BufferedChanged?.Invoke();
            Playing = playing;
            Loaded = row is not null;
            Title = row?.Title ?? "Nothing playing";
            Artist = row?.Artist ?? "";
            var changed = Track?.Key != row?.Key
                || Track?.Title != row?.Title
                || Track?.Artist != row?.Artist
                || !Equals(Track?.Artwork, row?.Artwork);
            Track = row;
            if (changed) TrackChanged?.Invoke();
            StateChanged?.Invoke();
        });
    }

    private static ulong ComputeBufferedMs(Google.Protobuf.Collections.RepeatedField<BufferedRange>? ranges, ulong durationMs)
    {
        if (ranges is null || ranges.Count == 0 || durationMs == 0) return 0;
        double maxMs = 0;
        foreach (var range in ranges)
        {
            if (range.HasTotal && range.Total > 0)
            {
                var ratio = Math.Clamp((double)range.End / range.Total, 0, 1);
                maxMs = Math.Max(maxMs, durationMs * ratio);
            }
        }
        return (ulong)Math.Round(maxMs);
    }

    private void SetPosition(double milliseconds, bool playing, long anchorTimestamp)
    {
        _positionMs = milliseconds;
        _positionTime = anchorTimestamp;
        _positionPlaying = playing;
    }

    private void NotifyCatalogAndQueue() => Dispatch(() =>
    {
        CatalogChanged?.Invoke();
        QueueChanged?.Invoke();
    });

    private void Report(bool connected, DaemonConnectionPhase phase, string status)
    {
        Dispatch(() =>
        {
            Phase = phase;
            Status = connected ? "" : (status.Length > 0 ? status : "Waiting for kopuzd…");
            if (!connected)
            {
                _stateRev = null;
                State = null;
                PositionToken = null;
                _positionPlaying = false;
                _bufferedMs = 0;
                Playing = false;
                Loaded = false;
                Title = "Nothing playing";
                Artist = "";
                Debug.WriteLine(status);
                var hadTrack = Track is not null;
                Track = null;
                if (hadTrack) TrackChanged?.Invoke();
                StateChanged?.Invoke();
            }
            Connected = connected;
        });
    }

    private void Send<T>(Func<CancellationToken, Task<T>> command)
    {
        var token = _lifetime;
        if (token.IsCancellationRequested) return;
        _ = SendAsync();
        async Task SendAsync()
        {
            try
            {
                await command(token).ConfigureAwait(false);
                SetCommandError("");
            }
            catch (RpcException error) when (!token.IsCancellationRequested)
            {
                SetCommandError(Session.DescribeError(error));
            }
            catch (Exception error) when (token.IsCancellationRequested &&
                error is RpcException or OperationCanceledException or ObjectDisposedException)
            {
            }
            catch (Exception error) when (!token.IsCancellationRequested)
            {
                SetCommandError(error.Message);
            }
        }
    }

    /// <summary><c>KOPUZD</c>, else a kopuzd.exe beside this app, else the one on <c>PATH</c>; returns an error message when launch fails.</summary>
    private string? StartDaemon()
    {
        var beside = Path.Combine(AppContext.BaseDirectory, "kopuzd.exe");
        var program = Environment.GetEnvironmentVariable("KOPUZD") is { Length: > 0 } set
            ? set
            : File.Exists(beside) ? beside : "kopuzd.exe";
        var start = new ProcessStartInfo(program)
        {
            CreateNoWindow = true,
            UseShellExecute = false,
        };
        start.ArgumentList.Add("--socket");
        start.ArgumentList.Add($@"\\.\pipe\{PipeName}");
        start.ArgumentList.Add("--exit-with-app");
        try
        {
            _spawnedProcess?.Dispose();
            var process = Process.Start(start);
            _spawnedProcess = process;
            if (process is not null)
            {
                process.EnableRaisingEvents = true;
                process.Exited += (_, _) =>
                {
                    if (ReferenceEquals(_spawnedProcess, process))
                        _launchedOwnDaemon = false;
                };
                _launchedOwnDaemon = !process.HasExited;
            }
            else
            {
                _launchedOwnDaemon = false;
            }
            return process is not null
                ? null
                : "Couldn't start kopuzd. Make sure kopuzd.exe is installed beside Kopuz.exe or on PATH.";
        }
        catch (Exception error) when (error is Win32Exception or FileNotFoundException)
        {
            _spawnedProcess = null;
            _launchedOwnDaemon = false;
            Debug.WriteLine($"could not start kopuzd: {error.Message}");
            return $"Couldn't start kopuzd ({error.Message}). Make sure kopuzd.exe is installed beside Kopuz.exe or on PATH.";
        }
    }

    private bool Set<T>(ref T field, T value, [CallerMemberName] string name = "")
    {
        if (EqualityComparer<T>.Default.Equals(field, value))
            return false;
        field = value;
        Changed(name);
        return true;
    }

    private void Changed(string name) => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(name));
}
