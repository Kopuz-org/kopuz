/// The daemon contract, generated at build time from `shared/proto/proto/kopuz.proto`.
public enum Contract {
    /// Keep in sync with shared/api/src/lib.rs. The live test checks the built daemon.
    public static let wireRevision: UInt32 = 4
    public static let socketName = "kopuzd.sock"
}
