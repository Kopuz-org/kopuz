import Foundation
import IOKit
import QuartzCore

// Sample from outside the application. WindowServer CPU and the GPU counters include
// other windows, so only compare visible, repeated runs on the same quiet display.
guard CommandLine.arguments.count == 2, let pid = Int32(CommandLine.arguments[1]) else {
    fatalError("Pass the WindowServer PID")
}

func serverCPU() throws -> Double {
    let process = Process()
    process.executableURL = URL(filePath: "/bin/ps")
    process.arguments = ["-p", String(pid), "-o", "time="]
    let pipe = Pipe()
    process.standardOutput = pipe
    try process.run()
    let data = pipe.fileHandleForReading.readDataToEndOfFile()
    process.waitUntilExit()
    let time = String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
    guard process.terminationStatus == 0, !time.isEmpty else { throw CocoaError(.fileReadUnknown) }
    return time.split(separator: ":").compactMap { Double($0) }.reduce(0) { $0 * 60 + $1 }
}

let gpu = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("IOAccelerator"))
guard gpu != IO_OBJECT_NULL else { fatalError("No GPU counters available") }
defer { IOObjectRelease(gpu) }
print("uptime,server_seconds,gpu_pct,renderer_pct,tiler_pct")
while true {
    let cpu = try serverCPU()
    let now = CACurrentMediaTime()
    let counters = IORegistryEntryCreateCFProperty(gpu, "PerformanceStatistics" as CFString, nil, 0)
    guard let stats = counters?.takeRetainedValue() as? [String: Any],
          let device = stats["Device Utilization %"] as? Int,
          let render = stats["Renderer Utilization %"] as? Int,
          let tiler = stats["Tiler Utilization %"] as? Int else { fatalError("Missing GPU counters") }
    print("\(now),\(cpu),\(device),\(render),\(tiler)")
    fflush(stdout)
    Thread.sleep(forTimeInterval: 0.1)
}
