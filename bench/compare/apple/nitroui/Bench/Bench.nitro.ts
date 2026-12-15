// The probe as a Nitro HybridObject (setup.sh puts this file in Modules/Bench/src/): its Swift
// side is HybridBench.swift over ../../probe-swift/BenchProbe.swift.
import { Android, iOS, type HybridObject } from 'nitro-core'

export * from '#nitro/Bench'

@iOS({ language: 'swift', implementation: { className: 'HybridBench' } })
@Android({ language: 'kotlin', implementation: { className: 'HybridBench' } })
export declare class Bench extends HybridObject {
  public constructor()
  command(line: string): void
  mode(): string
  screenWidth(): number
}
