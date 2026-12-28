import KopuzProto
import SwiftUI

struct IntegrationControls: View {
    var quick = false
    @State private var panels: [Kopuz_V1_IntegrationPanel] = []
    @State private var loaded = false
    @State private var pollError: String?
    @State private var actionError: String?
    @State private var revision = 0
    private var daemon: Daemon { .shared }

    private struct VisibleSection: Identifiable {
        let panelID: String
        let sectionKey: String
        let heading: String
        let controls: [Kopuz_V1_PanelControl]
        var id: String { "\(panelID)|\(sectionKey)" }
    }

    private var visibleSections: [VisibleSection] {
        panels.flatMap { panel in
            panel.sections.compactMap { section in
                let controls = section.controls.filter { !quick || $0.quick }
                guard !controls.isEmpty else { return nil }
                let heading = [panel.name.string, section.title].filter { !$0.isEmpty }.joined(separator: " — ")
                return VisibleSection(panelID: panel.id, sectionKey: section.key, heading: heading, controls: controls)
            }
        }
    }

    var body: some View {
        let sections = visibleSections
        let visibleError = actionError ?? pollError
        Group {
            if let visibleError {
                Section {
                    Label(visibleError, systemImage: "exclamationmark.triangle.fill")
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            ForEach(sections) { section in
                Section {
                    ForEach(section.controls, id: \.key) { control in
                        PanelRow(control: control) { value, text in
                            await send(.with {
                                $0.id = section.panelID
                                $0.section = section.sectionKey
                                $0.control = control.key
                                $0.value = value
                                $0.text = text
                            })
                        }
                    }
                } header: {
                    if !section.heading.isEmpty { Text(section.heading) }
                }
            }
            if quick, sections.isEmpty, visibleError == nil {
                Section {
                    if !loaded {
                        ProgressView()
                            .frame(maxWidth: .infinity, minHeight: 160)
                    } else {
                        ContentUnavailableView(
                            "No Quick Controls",
                            systemImage: "slider.horizontal.3",
                            description: Text("Connect an integration with quick controls to manage it here.")
                        )
                        .frame(maxWidth: .infinity, minHeight: 160)
                    }
                }
            }
        }
        .task(id: "\(revision)-\(daemon.connected)") {
            guard let api = daemon.api else {
                if !panels.isEmpty { panels = [] }
                loaded = true
                return
            }
            while !Task.isCancelled {
                do {
                    let updated = try await api.getIntegrationPanels(.init()).panels
                    try Task.checkCancellation()
                    if panels != updated { panels = updated }
                    pollError = nil
                    loaded = true
                    try await Task.sleep(for: .seconds(2))
                } catch {
                    if Task.isCancelled { return }
                    pollError = Daemon.describe(error)
                    loaded = true
                    try? await Task.sleep(for: .seconds(5))
                }
            }
        }
    }

    @MainActor
    private func send(_ request: Kopuz_V1_ActOnIntegrationRequest) async -> Bool {
        guard let api = daemon.api else {
            let message = fluent("daemon_unreachable")
            actionError = message
            daemon.raise(Notice(level: .error, text: message))
            return false
        }
        do {
            _ = try await api.actOnIntegration(request)
            actionError = nil
            revision += 1
            return true
        } catch {
            let message = Daemon.describe(error)
            actionError = message
            daemon.raise(Notice(level: .error, text: message))
            return false
        }
    }
}

private struct PanelRow: View {
    let control: Kopuz_V1_PanelControl
    let send: @MainActor (Float, String) async -> Bool
    @State private var dragging: Float?
    @State private var submitted: Float?
    @State private var pendingToggle: Bool?
    @State private var pendingChoice: String?
    @State private var busy = false

    var body: some View {
        let kind = control.kind
        switch kind.tag {
        case .status:
            LabeledContent(control.label, value: control.text)

        case .meter:
            ProgressView(control.label, value: Double(min(max(control.value, 0), 1)))

        case .button:
            HStack(spacing: 8) {
                Button(control.label) {
                    guard !busy else { return }
                    busy = true
                    Task {
                        _ = await send(0, "")
                        busy = false
                    }
                }
                .disabled(busy)
                if busy {
                    ProgressView().controlSize(.small)
                }
            }

        case .toggle:
            let on = pendingToggle ?? (control.value >= 0.5)
            Toggle(control.label, isOn: Binding(
                get: { on },
                set: { next in
                    pendingToggle = next
                    Task {
                        let ok = await send(next ? 1 : 0, "")
                        if !ok || (control.value >= 0.5) == next {
                            pendingToggle = nil
                        } else {
                            try? await Task.sleep(for: .milliseconds(450))
                            if pendingToggle == next { pendingToggle = nil }
                        }
                    }
                }
            ))
            .onChange(of: control.value) { pendingToggle = nil }

        case .slider where kind.max > kind.min:
            let shown = min(max(dragging ?? submitted ?? control.value, kind.min), kind.max)
            let binding = Binding(get: { shown }, set: { dragging = $0 })
            let finish: (Bool) -> Void = { editing in
                guard !editing, let value = dragging else { return }
                submitted = value
                dragging = nil
                Task {
                    let ok = await send(value, "")
                    if !ok {
                        submitted = nil
                    } else {
                        // Clear optimistic override after the post-action refresh settles, even if
                        // the daemon clamped or rounded the value back to its previous reading.
                        try? await Task.sleep(for: .milliseconds(450))
                        if submitted == value { submitted = nil }
                    }
                }
            }
            if kind.step > 0 {
                Slider(value: binding, in: kind.min...kind.max, step: kind.step, label: { Text(control.label) }, onEditingChanged: finish)
                    .onChange(of: control.value) { submitted = nil }
            } else {
                Slider(value: binding, in: kind.min...kind.max, label: { Text(control.label) }, onEditingChanged: finish)
                    .onChange(of: control.value) { submitted = nil }
            }

        case .choice:
            let current = pendingChoice ?? control.text
            Picker(control.label, selection: Binding(
                get: { current },
                set: { next in
                    pendingChoice = next
                    Task {
                        let ok = await send(0, next)
                        if !ok || control.text == next {
                            pendingChoice = nil
                        } else {
                            try? await Task.sleep(for: .milliseconds(450))
                            if pendingChoice == next { pendingChoice = nil }
                        }
                    }
                }
            )) {
                if !kind.options.contains(where: { $0.value == current }) {
                    Text(current.isEmpty ? String(localized: "Choose…") : current).tag(current)
                }
                ForEach(kind.options, id: \.value) { option in
                    Text(option.hasUnavailable ? "\(option.label.string) (\(option.unavailable.string))" : option.label.string)
                        .tag(option.value)
                        .disabled(option.hasUnavailable)
                }
            }
            .onChange(of: control.text) { pendingChoice = nil }

        default:
            EmptyView()
        }
    }
}
