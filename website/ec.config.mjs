// Expressive Code settings live here because they hold functions, which Astro cannot pass through its config.
import { defineEcConfig } from '@astrojs/starlight/expressive-code';
import uni from '../editors/shiki/uni.mjs';
import { pluginRunnable } from './src/plugins/runnable.mjs';

export default defineEcConfig({
	shiki: { langs: uni },
	plugins: [pluginRunnable()],
});
