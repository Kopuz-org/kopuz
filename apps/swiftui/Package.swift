// swift-tools-version: 6.0

import Foundation
import PackageDescription

// perf/run.sh builds with KOPUZ_PERF set to compile in the scripted frame measurement.
let perf: [SwiftSetting] = ProcessInfo.processInfo.environment["KOPUZ_PERF"] == nil ? [] : [.define("KOPUZ_PERF")]

let package = Package(
    name: "Kopuz",
    platforms: [.macOS(.v15)],
    dependencies: [
        .package(url: "https://github.com/grpc/grpc-swift-2.git", from: "2.0.0"),
        .package(url: "https://github.com/grpc/grpc-swift-nio-transport.git", from: "2.0.0"),
        .package(url: "https://github.com/grpc/grpc-swift-protobuf.git", from: "2.0.0"),
        .package(url: "https://github.com/apple/swift-protobuf.git", from: "1.28.0"),
    ],
    targets: [
        .target(
            name: "KopuzProto",
            dependencies: [
                .product(name: "GRPCCore", package: "grpc-swift-2"),
                .product(name: "GRPCProtobuf", package: "grpc-swift-protobuf"),
                .product(name: "SwiftProtobuf", package: "swift-protobuf"),
            ],
            plugins: [
                .plugin(name: "GRPCProtobufGenerator", package: "grpc-swift-protobuf"),
            ]
        ),
        .testTarget(
            name: "KopuzTests",
            dependencies: ["Kopuz", "KopuzProto", .product(name: "GRPCCore", package: "grpc-swift-2")]
        ),
        .executableTarget(
            name: "Kopuz",
            dependencies: [
                "KopuzProto",
                .product(name: "GRPCCore", package: "grpc-swift-2"),
                .product(name: "GRPCNIOTransportHTTP2", package: "grpc-swift-nio-transport"),
            ],
            swiftSettings: perf
        ),
    ]
)
