// The probe as One's JavaScript sees it: `import { Bench } from '../native/BenchProbe/Bench.swift'`
// and `Bench.command('ready')` (every method is an async function there).
import Foundation

@MainActor final class Bench: PeachModule {
  init() {}

  func command(_ line: String) {
    BenchProbe.command(line)
  }

  func mode() -> String {
    BenchProbe.mode()
  }

  func screenWidth() -> Double {
    BenchProbe.screenWidth()
  }
}
