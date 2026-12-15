// The probe for NitroUI (setup.sh puts this file and BenchProbe.swift in Modules/Bench/ios/).
internal import NitroModules

final class HybridBench: HybridBenchSpec {
  func command(line: String) throws {
    BenchProbe.command(line)
  }

  func mode() throws -> String {
    BenchProbe.mode()
  }

  func screenWidth() throws -> Double {
    BenchProbe.screenWidth()
  }
}
