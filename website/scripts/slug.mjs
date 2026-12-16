// Heading anchors as GitHub and Starlight make them (github-slugger's rules), so that links
// written for GitHub keep working on the site.
import { slug as gslug } from 'github-slugger';

export function slug(text) {
	return gslug(text.replace(/`/g, ''));
}
