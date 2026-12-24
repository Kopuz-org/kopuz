import KopuzProto
import SwiftUI

struct IntegrationControls: View {
    var quick = false
    @State private var panels: [Kopuz_V1_IntegrationPanel] = []
    @State private var loaded = false
    @State private var error: String?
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
                let heading = [panel.name.string, section.title].filter { !$0.isEmpty }.joined(separator: " · ")
                return VisibleSection(panelID: panel.id, sectionKey: section.key, heading: heading, controls: controls)
            }
        }
    }

    var body: some View {
        let sections = visibleSections
        Group {
            if let error {
                Section {
                    Label(error, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            ForEach(sections) { section in
                Section {
                    ForEach(section.controls, id: \.key) { control in
                        PanelRow(control: control) { value, text in
                            send(.with {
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
            if quick, sections.isEmpty, error == nil {
                Section {
                    if !loaded {
                        ProgressView().frame(maxWidth: .infinity)
                    } else {
                        Text("No quick controls available").foregroundStyle(.secondary)
                    }
                }
            }
        }
        .task(id: "\(revision)-\(daemon.connected)") {
            guard let api = daemon.api else {
                loaded = true
                return
            }
            while !Task.isCancelled {
                do {
                    let updated = try await api.getIntegrationPanels(.init()).panels
                    try Task.checkCancellation()
                    if panels != updated { panels = updated }
                    error = nil
                    loaded = true
                    try await Task.sleep(for: .seconds(2))
                } catch {
                    if Task.isCancelled { return }
                    self.error = Daemon.describe(error)
                    loaded = true
                    try? await Task.sleep(for: .seconds(5))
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
            } catch { self.error = Daemon.describe(error) }
            revision += 1
        }
    }
}

private struct PanelRow: View {
    let control: Kopuz_V1_PanelControl
    let send: (Float, String) -> Void
    @State private var dragging: Float?
    @State private var submitted: Float?

    var body: some View {
        let kind = control.kind
        switch kind.tag {
        case .status:
            LabeledContent(control.label, value: control.text)
        case .meter:
            ProgressView(control.label, value: Double(min(max(control.value, 0), 1)))
        case .button:
            Button(control.label) { send(0, "") }
        case .toggle:
            Toggle(control.label, isOn: Binding(get: { control.value >= 0.5 }, set: { send($0 ? 1 : 0, "") }))
        case .slider where kind.max > kind.min:
            let step = kind.step > 0 ? kind.step : (kind.max - kind.min) / 100
            let shown = min(max(dragging ?? submitted ?? control.value, kind.min), kind.max)
            Slider(value: Binding(get: { shown }, set: { dragging = $0 }),
                   in: kind.min...kind.max, step: step) {
                Text(control.label)
            } onEditingChanged: { editing in
                guard !editing, let value = dragging else { return }
                submitted = value
                send(value, "")
                dragging = nil
            }
            .onChange(of: control.value) { submitted = nil }
        case .choice:
            Picker(control.label, selection: Binding(get: { control.text }, set: { send(0, $0) })) {
                if !kind.options.contains(where: { $0.value == control.text }) {
                    Text(control.text.isEmpty ? String(localized: "Choose…") : control.text).tag(control.text)
                }
                ForEach(kind.options, id: \.value) { option in
                    Text(option.hasUnavailable ? "\(option.label.string) (\(option.unavailable.string))" : option.label.string)
                        .tag(option.value)
                        .disabled(option.hasUnavailable)
                }
            }
        default: EmptyView()
        }
    }
}
