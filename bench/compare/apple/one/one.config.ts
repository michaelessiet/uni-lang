// The benchmark's app in One (v3, its own engine, not React Native): ../README.md, "One".
import type { OneProjectOptions } from 'one'

export default {
  app: {
    name: 'Bench',
    scheme: 'unibench',
  },
  native: {
    app: {
      ios: { bundleId: 'dev.uni.bench.one' },
    },
  },
  router: { root: 'app' },
} satisfies OneProjectOptions
