import Foundation
import os

/// The app's system log, for finding out what a reply really did: every model round, tool call, Python run,
/// timeout, kill and file handed to the user. Read it in Console.app (filter on the subsystem) or with
///     log stream --level debug --predicate 'subsystem == "de.fz-juelich.blablador"'
/// Names, timings, sizes and errors are public; what the user or model wrote (code, arguments) is logged at debug
/// level and stays private (shown as <private>) unless the private-data profile is installed, as Apple intends.
enum AppLog {
    static let subsystem = "de.fz-juelich.blablador"
    static let tools = Logger(subsystem: subsystem, category: "tools")
    static let python = Logger(subsystem: subsystem, category: "python")
    static let model = Logger(subsystem: subsystem, category: "model")
    static let files = Logger(subsystem: subsystem, category: "files")
}
