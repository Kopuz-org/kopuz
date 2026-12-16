import KopuzProto
import SwiftUI

struct JobOutcome: Identifiable {
    let id: String
    let kind: Kopuz_V1_JobKind
    let stopped: Bool
    let success: Bool
    let message: String
    let automatic: Bool

    init(_ finished: Kopuz_V1_JobFinished, stopped: Bool) {
        id = finished.id
        kind = finished.kind
        self.stopped = stopped
        success = finished.ok && !stopped
        automatic = finished.automatic
        if stopped { message = fluent("job_stopped") }
        else if finished.ok { message = fluent("done_editing") }
        else if finished.hasError { message = finished.error.displayMessage }
        else { message = fluent("mac_job_failed") }
    }

    var notification: Notice? {
        guard !stopped, !success || !automatic else { return nil }
        let label = success ? fluent("job_finished", ["job": kind.title]) : "\(kind.title): \(message)"
        return Notice(level: success ? .info : .error, text: label, job: kind)
    }
}

func activityBadge(_ count: Int) -> Text? {
    count > 0 ? Text(count > 9 ? "9+" : String(count)) : nil
}

struct ActivityButtons: View {
    private var daemon: Daemon { .shared }
    private var batch: DownloadBatch { Downloads.shared.batch }
    @State private var open = false
    @State private var downloads = false

    var body: some View {
        let count = daemon.jobs.count
        let pending = batch.pending
        let failed = batch.failed.count
        Button(fluent("activity"), systemImage: "waveform.path.ecg") { open.toggle() }
            .badge(activityBadge(count))
            .help(fluent("activity"))
            .accessibilityValue(Text(fluent("mac_arg1_running", ["v1": "\(count)"])))
            .popover(isPresented: $open) { ActivityList() }
        Button(fluent("downloader"), systemImage: "arrow.down.circle") { downloads.toggle() }
            .badge(failed > 0 ? Text("!") : activityBadge(pending))
            .popover(isPresented: $downloads) {
                DownloadQueue {
                    downloads = false
                    Shell.shared.select(.downloads)
                }
            }
            .help(pending + failed > 0 ? fluent("mac_arg1_pending_arg2_failed", ["v1": "\(pending)", "v2": "\(failed)"]) : fluent("downloader"))
            .accessibilityValue(Text(fluent("mac_arg1_pending_arg2_failed", ["v1": "\(pending)", "v2": "\(failed)"])))
        NotificationBell()
    }
}

/// Keep the system popover's material visible behind the entire contents. Only long
/// collections need a scroll view, including when a message wraps across several lines.
struct ToolbarPopover<Actions: View, Rows: View>: View {
    let title: String
    @ViewBuilder var actions: () -> Actions
    @ViewBuilder var rows: () -> Rows

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text(title).font(.headline).accessibilityAddTraits(.isHeader)
                Spacer()
                actions()
            }
            .buttonStyle(.bordered)
            PopoverContent {
                VStack(alignment: .leading, spacing: 12) { rows() }
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(16)
        .frame(width: 344)
    }
}

struct PopoverEmpty: View {
    let title: String
    let symbol: String

    var body: some View {
        ContentUnavailableView {
            Label(title, systemImage: symbol)
                .labelStyle(.titleAndIcon)
                .font(.body)
        }
        .frame(height: 88)
    }
}

struct PopoverContent<Content: View>: View {
    @ViewBuilder var content: () -> Content

    var body: some View {
        ViewThatFits(in: .vertical) {
            content().fixedSize(horizontal: false, vertical: true)
            ScrollView {
                content().padding(.trailing, 8)
            }
            .playingPaneEdges(fade: 18)
        }
        .frame(maxHeight: 320)
        .fixedSize(horizontal: false, vertical: true)
    }
}

private struct ActivityList: View {
    private var daemon: Daemon { .shared }

    var body: some View {
        let running = daemon.runningJobs
        let finished = daemon.finishedJobs
        ToolbarPopover(title: fluent("activity")) {
            if daemon.capabilities.scanFolders, !running.contains(where: { $0.kind == .scan }) {
                Button(fluent("rescan_library"), systemImage: "arrow.clockwise") { daemon.startJob(.scan) }
            }
        } rows: {
            if running.isEmpty && finished.isEmpty {
                PopoverEmpty(title: fluent("mac_no_activity"), symbol: "waveform.path.ecg")
            } else {
                ForEach(running, id: \.id) { job in
                    VStack(alignment: .leading, spacing: 4) {
                        JobProgressView(job: job)
                        if job.kind == .audioRip {
                            Button(fluent("mac_show_details")) { RipSession.shared.present(RipSession.shared.keys) }
                                .buttonStyle(.link)
                        }
                        if job.automatic || (!job.hasMessage && !job.phase.isEmpty) || (job.hasTotal && job.hasMessage) {
                            HStack {
                                if job.automatic { Label(fluent("job_scheduled"), systemImage: "clock") }
                                if !job.hasMessage { Text(job.phase) }
                                Spacer()
                                if job.hasTotal && job.hasMessage { Text("\(job.current) / \(job.total)").monospacedDigit() }
                            }
                            .font(.caption)
                        }
                    }
                }
                ForEach(finished) { job in
                    HStack {
                        Image(systemName: job.stopped ? "stop.circle" : job.success ? "checkmark.circle" : "exclamationmark.triangle")
                        Text(job.kind.title)
                        Spacer()
                        Text(job.message).foregroundStyle(.secondary).textSelection(.enabled)
                    }
                }
            }
        }
    }
}
