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
        if stopped { message = String(localized: "Stopped") }
        else if finished.ok { message = String(localized: "Done") }
        else if finished.hasError { message = finished.error.displayMessage }
        else { message = String(localized: "Job failed") }
    }

    var notification: Notice? {
        guard !stopped, !success || !automatic else { return nil }
        let label = success ? fluent("job_finished", ["job": kind.title]) : "\(kind.title): \(message)"
        return Notice(level: success ? .info : .error, text: label, job: kind)
    }
}

struct ActivityButtons: View {
    private var daemon: Daemon { .shared }
    private var batch: DownloadBatch { Downloads.shared.batch }
    @State private var open = false

    var body: some View {
        let count = daemon.jobs.count
        let pending = batch.pending
        let failed = batch.failed.count
        Button("Activity", systemImage: "waveform.path.ecg") { open.toggle() }
            .statusCount(count)
            .help("Activity")
            .accessibilityValue(Text("\(count) running"))
            .popover(isPresented: $open) { ActivityList() }
        Button("Downloads", systemImage: "arrow.down.circle") { Shell.shared.select(.downloads) }
            .statusCount(pending, failed: failed > 0)
            .help(pending + failed > 0 ? String(localized: "\(pending) pending, \(failed) failed") : String(localized: "Downloads"))
            .accessibilityValue(Text("\(pending) pending, \(failed) failed"))
        NotificationBell()
    }
}

extension View {
    func statusCount(_ count: Int, failed: Bool = false) -> some View {
        overlay(alignment: .topTrailing) {
            if failed || count > 0 {
                Text(failed ? "!" : count > 9 ? "9+" : String(count))
                    .font(.caption2.weight(.bold)).monospacedDigit()
                    .padding(.horizontal, 3).frame(minWidth: 14, minHeight: 14)
                    .foregroundStyle(.white).background(.red, in: .capsule)
                    .offset(x: -2, y: 1).allowsHitTesting(false).accessibilityHidden(true)
            }
        }
    }
}

private struct ActivityList: View {
    private var daemon: Daemon { .shared }

    var body: some View {
        let running = daemon.runningJobs
        let finished = daemon.finishedJobs
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Activity").font(.headline)
                Spacer()
                if daemon.capabilities.scanFolders, !running.contains(where: { $0.kind == .scan }) {
                    Button("Rescan Library", systemImage: "arrow.clockwise") { daemon.startJob(.scan) }
                }
            }
            Divider()
            if running.isEmpty && finished.isEmpty {
                ContentUnavailableView("No Activity", systemImage: "waveform.path.ecg")
                    .frame(height: 110)
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: 14) {
                        ForEach(running, id: \.id) { job in
                            VStack(alignment: .leading, spacing: 4) {
                                JobProgressView(job: job)
                                if job.kind == .audioRip {
                                    Button("Show Details") { RipSession.shared.present(RipSession.shared.keys) }
                                        .buttonStyle(.link)
                                }
                                HStack {
                                    if job.automatic { Label("Scheduled", systemImage: "clock") }
                                    if !job.hasMessage { Text(job.phase) }
                                    Spacer()
                                    if job.hasTotal { Text("\(job.current) / \(job.total)").monospacedDigit() }
                                }
                                .font(.caption).foregroundStyle(.secondary)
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
                .frame(maxHeight: 340).fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(16).frame(width: 370)
    }
}
