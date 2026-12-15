// Android is not measured: this only matches the spec, so that Nitrogen's bindings compile.
package com.margelo.nitro.app.bench

class HybridBench : HybridBenchSpec() {
  override fun command(line: String) {}

  override fun mode(): String = "list"

  override fun screenWidth(): Double = 0.0

  companion object : HybridBenchSpec.Companion {
    override fun constructor() = HybridBench()
  }
}
