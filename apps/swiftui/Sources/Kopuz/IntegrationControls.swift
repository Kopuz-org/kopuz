import KopuzProto
import SwiftUI

struct IntegrationControls: View {
    var quick = false
    @State private var panels: [Kopuz_V1_IntegrationPanel] = []
    @State private var loading = true
    @State private var error: String?
    @State private var revision = 0
    @Environment(\.appearsActive) private var appearsActive
    private var daemon: Daemon { .shared }

    var body: some View {
        Section {
            // An empty Form section never mounts its task.
            if loading { ProgressView(fluent("mac_loading_controls") + "…").controlSize(.small) }
            if let error {
                LabeledContent {
                    Button(fluent("retry")) { revision += 1 }
                } label: { Label(error, systemImage: "exclamationmark.triangle") }
            }
            ForEach(panels, id: \.id) { panel in
                ForEach(panel.sections, id: \.key) { section in
                    let controls = section.controls.filter { !quick || $0.quick }
                    if !controls.isEmpty {
                        Text([panel.name.string, section.title].filter { !$0.isEmpty }.joined(separator: " · "))
                            .font(.headline)
                            .accessibilityAddTraits(.isHeader)
                        ForEach(controls, id: \.key) { control in
                            PanelRow(control: control) { value, text in
                                send(.with {
                                    $0.id = panel.id
                                    $0.section = section.key
                                    $0.control = control.key
                                    $0.value = value
                                    $0.text = text
                                })
                            }
                        }
                    }
                }
            }
            if quick, !loading, panels.allSatisfy({ $0.sections.allSatisfy { !$0.controls.contains(where: \.quick) } }) {
                Text(fluent("mac_no_quick_controls_available")).foregroundStyle(.secondary)
            }
        }
        .task(id: "\(revision)-\(appearsActive)") {
            guard let api = daemon.api else { return }
            while !Task.isCancelled {
                do {
                    let updated = try await api.getIntegrationPanels(.init()).panels
                    try Task.checkCancellation()
                    if loading { loading = false }
                    if error != nil { error = nil }
                    if panels != updated { panels = updated }
                    // Read once more when the window comes back to the front.
                    guard appearsActive else { return }
                    try await Task.sleep(for: quick ? .milliseconds(200) : .seconds(2))
                } catch {
                    if !Task.isCancelled {
                        loading = false
                        self.error = Daemon.describe(error)
                    }
                    return
                }
            }
        }
    }

    private func send(_ request: Kopuz_V1_ActOnIntegrationRequest) {
        Task {
            guard let api = daemon.api else { return }
            do {
                _ = try await api.actOnIntegration(request)
                error = nil
            } catch {
                self.error = Daemon.describe(error)
                daemon.raise(.failure(error))
            }
            revision += 1
        }
    }
}

private struct PanelRow: View {
    let control: Kopuz_V1_PanelControl
    let send: (Float, String) -> Void
    @State private var dragging: Float?

    var body: some View {
        let kind = control.kind
        switch kind.tag {
        case .status:
            LabeledContent(control.label, value: control.text)
        case .meter:
            let level = Double(min(max(control.value, 0), 1))
            ProgressView(value: level) {
                Text(control.label)
            } currentValueLabel: {
                Text(level, format: .percent.precision(.fractionLength(0))).monospacedDigit()
            }
        case .button:
            Button(control.label) { send(0, "") }
        case .toggle:
            Toggle(control.label, isOn: Binding(get: { control.value >= 0.5 }, set: { send($0 ? 1 : 0, "") }))
        case .slider where kind.max > kind.min:
            let step = kind.step > 0 ? kind.step : (kind.max - kind.min) / 100
            Slider(value: Binding(get: { dragging ?? control.value }, set: { dragging = $0 }),
                   in: kind.min...kind.max, step: step) {
                Text(control.label)
                Text(dragging ?? control.value, format: .number.precision(.fractionLength(0...3))).monospacedDigit()
            } onEditingChanged: { editing in
                guard !editing, let value = dragging else { return }
                send(value, "")
                dragging = nil
            }
        case .choice:
            Picker(control.label, selection: Binding(get: { control.text }, set: { send(0, $0) })) {
                ForEach(kind.options, id: \.value) { option in
                    Text(option.label.string).tag(option.value).disabled(option.hasUnavailable)
                }
            }
        default: EmptyView()
        }
    }
}
